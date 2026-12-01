use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Problem, Result, auth, campaigns, outbox, query_value};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandEnvelope {
    protocol_version: u32,
    command_id: Uuid,
    #[serde(rename = "type")]
    kind: CommandKind,
    expected_revision: Option<Uuid>,
    payload: SendNotification,
}

#[derive(Debug, Clone, Deserialize)]
enum CommandKind {
    #[serde(rename = "notification.send")]
    NotificationSend,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SendNotification {
    recipient_id: Uuid,
    message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandResult {
    pub protocol_version: u32,
    pub command_id: Uuid,
    pub status: String,
    pub revision: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<CommandError>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct CommandError {
    pub code: String,
    pub message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RevisionQuery {
    recipient_id: Uuid,
}

#[derive(Serialize)]
pub(super) struct Revision {
    revision: Option<Uuid>,
}

pub(super) async fn revision(
    State(pool): State<PgPool>,
    Path((campaign, session)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    query: std::result::Result<Query<RevisionQuery>, QueryRejection>,
) -> Result<Json<Revision>> {
    let recipient = query_value(query)?.recipient_id;
    let mut tx = pool.begin().await?;
    let actor = auth::authenticate_in(&mut tx, &headers).await?;
    require_dm(&mut tx, campaign, session, actor.id).await?;
    let enrollment = recipient_enrollment(&mut tx, campaign, recipient).await?;
    let revision = sqlx::query_scalar(
        "SELECT revision FROM grimoria.notification_revisions
         WHERE campaign_id = $1 AND session_id = $2 AND recipient_id = $3
           AND recipient_joined_at = $4",
    )
    .bind(campaign)
    .bind(session)
    .bind(recipient)
    .bind(enrollment)
    .fetch_optional(&mut *tx)
    .await?
    .flatten();
    tx.commit().await?;
    Ok(Json(Revision { revision }))
}

pub(super) async fn submit(
    State(pool): State<PgPool>,
    Path((campaign, session)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    body: std::result::Result<Json<CommandEnvelope>, JsonRejection>,
) -> Result<Json<CommandResult>> {
    let Json(envelope) = body.map_err(|_| Problem::bad("Richiesta JSON non valida"))?;
    Ok(Json(
        command_authenticated(&pool, campaign, session, &headers, envelope).await?,
    ))
}

pub async fn command_authenticated(
    pool: &PgPool,
    campaign: Uuid,
    session: Uuid,
    headers: &HeaderMap,
    envelope: CommandEnvelope,
) -> Result<CommandResult> {
    let mut tx = pool.begin().await?;
    let actor = auth::authenticate_in(&mut tx, headers).await?;
    let result = command_in(&mut tx, campaign, session, actor.id, envelope).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn command_in(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    session: Uuid,
    actor: Uuid,
    envelope: CommandEnvelope,
) -> Result<CommandResult> {
    if envelope.protocol_version != 1 || envelope.command_id.is_nil() {
        return Err(Problem::bad(
            "Versione del protocollo o identificatore del comando non valido",
        ));
    }
    match envelope.kind {
        CommandKind::NotificationSend => {
            send_notification(tx, campaign, session, actor, envelope).await
        }
    }
}

async fn require_dm(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    session: Uuid,
    actor: Uuid,
) -> Result<()> {
    if campaigns::require_live_in(tx, campaign, session, actor).await? != "dm" {
        return Err(Problem::forbidden());
    }
    Ok(())
}

async fn recipient_enrollment(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    recipient: Uuid,
) -> Result<OffsetDateTime> {
    sqlx::query_scalar(
        "SELECT m.joined_at FROM grimoria.memberships m
         JOIN grimoria.accounts a ON a.id = m.account_id
         WHERE m.campaign_id = $1 AND m.account_id = $2 AND m.role = 'player'
           AND m.revoked_at IS NULL AND NOT a.suspended FOR SHARE OF a, m",
    )
    .bind(campaign)
    .bind(recipient)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)
}

struct NotificationCommand<'a> {
    campaign: Uuid,
    session: Uuid,
    actor: Uuid,
    command_id: Uuid,
    recipient: Uuid,
    enrollment: OffsetDateTime,
    expected_revision: Option<Uuid>,
    message: &'a str,
}

async fn send_notification(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    session: Uuid,
    actor: Uuid,
    envelope: CommandEnvelope,
) -> Result<CommandResult> {
    let message = envelope.payload.message.trim();
    if message.is_empty() || message.contains('\0') || message.chars().count() > 2000 {
        return Err(Problem::bad(
            "Il messaggio deve contenere da 1 a 2.000 caratteri validi",
        ));
    }
    require_dm(tx, campaign, session, actor).await?;
    let recipient = envelope.payload.recipient_id;
    let enrollment = recipient_enrollment(tx, campaign, recipient).await?;
    let command = NotificationCommand {
        campaign,
        session,
        actor,
        command_id: envelope.command_id,
        recipient,
        enrollment,
        expected_revision: envelope.expected_revision,
        message,
    };
    if let Some(result) = reserve_command(tx, &command).await? {
        return Ok(result);
    }
    let revision = lock_revision(tx, &command).await?;
    let result = if revision == command.expected_revision {
        apply_notification(tx, &command).await?
    } else {
        CommandResult {
            protocol_version: 1,
            command_id: command.command_id,
            status: "conflict".into(),
            revision,
            notification_id: None,
            error: Some(CommandError {
                code: "revision_conflict".into(),
                message: "Lo stato delle notifiche è cambiato. Aggiorna la revisione e riprova."
                    .into(),
            }),
        }
    };
    let outcome = serde_json::to_value(&result).map_err(|_| Problem::internal())?;
    sqlx::query(
        "UPDATE grimoria.command_receipts SET outcome = $5
         WHERE campaign_id = $1 AND session_id = $2 AND actor_id = $3 AND command_id = $4",
    )
    .bind(campaign)
    .bind(session)
    .bind(actor)
    .bind(command.command_id)
    .bind(outcome)
    .execute(&mut **tx)
    .await?;
    if result.notification_id.is_some() {
        outbox::notification_changed(tx, campaign, recipient).await?;
    }
    Ok(result)
}

async fn reserve_command(
    tx: &mut Transaction<'_, Postgres>,
    command: &NotificationCommand<'_>,
) -> Result<Option<CommandResult>> {
    let mut hash = Sha256::new();
    hash.update(b"notification.send\0");
    hash.update(command.recipient.as_bytes());
    match command.expected_revision {
        Some(revision) => {
            hash.update([1]);
            hash.update(revision.as_bytes());
        }
        None => hash.update([0]),
    }
    hash.update(command.message.as_bytes());
    let hash: [u8; 32] = hash.finalize().into();

    let reserved = sqlx::query(
        "INSERT INTO grimoria.command_receipts (campaign_id, session_id, actor_id, command_id,
             actor_joined_at, recipient_id, recipient_joined_at, request_hash)
         SELECT $1, $2, $3, $4, m.joined_at, $5, $6, $7
         FROM grimoria.memberships m WHERE m.campaign_id = $1 AND m.account_id = $3
         ON CONFLICT (campaign_id, session_id, actor_id, command_id) DO NOTHING",
    )
    .bind(command.campaign)
    .bind(command.session)
    .bind(command.actor)
    .bind(command.command_id)
    .bind(command.recipient)
    .bind(command.enrollment)
    .bind(hash.as_slice())
    .execute(&mut **tx)
    .await?;
    if reserved.rows_affected() == 1 {
        return Ok(None);
    }
    let record = sqlx::query_as::<_, (Vec<u8>, Value)>(
        "SELECT c.request_hash, c.outcome FROM grimoria.command_receipts c
         JOIN grimoria.memberships m ON m.campaign_id = c.campaign_id
            AND m.account_id = c.actor_id AND m.joined_at = c.actor_joined_at
         WHERE c.campaign_id = $1 AND c.session_id = $2 AND c.actor_id = $3 AND c.command_id = $4
           AND c.recipient_id = $5 AND c.recipient_joined_at = $6",
    )
    .bind(command.campaign)
    .bind(command.session)
    .bind(command.actor)
    .bind(command.command_id)
    .bind(command.recipient)
    .bind(command.enrollment)
    .fetch_optional(&mut **tx)
    .await?;
    match record {
        Some((previous_hash, outcome)) if previous_hash == hash => Ok(Some(
            serde_json::from_value(outcome).map_err(|_| Problem::internal())?,
        )),
        _ => Err(Problem::conflict(
            "Identificatore del comando già utilizzato",
        )),
    }
}

async fn lock_revision(
    tx: &mut Transaction<'_, Postgres>,
    command: &NotificationCommand<'_>,
) -> Result<Option<Uuid>> {
    sqlx::query(
        "INSERT INTO grimoria.notification_revisions (campaign_id, session_id, recipient_id, recipient_joined_at)
         VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
    )
    .bind(command.campaign)
    .bind(command.session)
    .bind(command.recipient)
    .bind(command.enrollment)
    .execute(&mut **tx)
    .await?;
    Ok(sqlx::query_scalar(
        "SELECT revision FROM grimoria.notification_revisions
         WHERE campaign_id = $1 AND session_id = $2 AND recipient_id = $3
           AND recipient_joined_at = $4 FOR UPDATE",
    )
    .bind(command.campaign)
    .bind(command.session)
    .bind(command.recipient)
    .bind(command.enrollment)
    .fetch_one(&mut **tx)
    .await?)
}

async fn apply_notification(
    tx: &mut Transaction<'_, Postgres>,
    command: &NotificationCommand<'_>,
) -> Result<CommandResult> {
    let revision = Uuid::new_v4();
    let notification: Uuid = sqlx::query_scalar(
        "INSERT INTO grimoria.notifications (id, campaign_id, session_id, recipient_id,
             recipient_joined_at, message, sender_id, sender_name)
         SELECT $1, $2, $3, $4, $5, $6, a.id, a.name
         FROM grimoria.accounts a JOIN grimoria.memberships m ON m.account_id = a.id
         WHERE a.id = $7 AND NOT a.suspended AND m.campaign_id = $2
           AND m.role = 'dm' AND m.revoked_at IS NULL
         RETURNING id",
    )
    .bind(Uuid::new_v4())
    .bind(command.campaign)
    .bind(command.session)
    .bind(command.recipient)
    .bind(command.enrollment)
    .bind(command.message)
    .bind(command.actor)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE grimoria.notification_revisions SET revision = $5
         WHERE campaign_id = $1 AND session_id = $2 AND recipient_id = $3
           AND recipient_joined_at = $4",
    )
    .bind(command.campaign)
    .bind(command.session)
    .bind(command.recipient)
    .bind(command.enrollment)
    .bind(revision)
    .execute(&mut **tx)
    .await?;
    Ok(CommandResult {
        protocol_version: 1,
        command_id: command.command_id,
        status: "applied".into(),
        revision: Some(revision),
        notification_id: Some(notification),
        error: None,
    })
}
