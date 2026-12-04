use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{Problem, Result, auth, campaigns};

mod audit;
mod commands;
mod outbox;
#[cfg(test)]
mod tests;

pub use audit::audit;
pub use commands::{CommandEnvelope, CommandResult, command_authenticated};
pub use outbox::{LiveEvent, Sync, changed, changed_for, invalidate, invalidate_for, sync};
pub(crate) use outbox::{PROJECTION_CHANGED, WAKE_CHANNEL};

#[cfg(test)]
use commands::command_in;

pub(in crate::platform) async fn changed_for_dms(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    kind: &str,
) -> Result<()> {
    let dms:Vec<Uuid>=sqlx::query_scalar("SELECT m.account_id FROM grimoria.memberships m JOIN grimoria.accounts a ON a.id=m.account_id WHERE m.campaign_id=$1 AND m.role='dm' AND m.revoked_at IS NULL AND NOT a.suspended ORDER BY m.account_id").bind(campaign).fetch_all(&mut **tx).await?;
    for dm in dms {
        changed_for(tx, campaign, dm, kind).await?;
    }
    Ok(())
}

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/instance/audit", get(audit::instance_audit))
        .route(
            "/api/v1/campaigns/{campaign}/audit",
            get(audit::campaign_audit),
        )
        .route(
            "/api/v1/campaigns/{campaign}/sync",
            get(outbox::campaign_sync),
        )
        .route(
            "/api/v1/campaigns/{campaign}/sessions/{session}/sync",
            get(outbox::session_sync),
        )
        .route(
            "/api/v1/campaigns/{campaign}/sessions/{session}/commands",
            post(commands::submit),
        )
        .route(
            "/api/v1/campaigns/{campaign}/sessions/{session}/notifications",
            get(list),
        )
        .route(
            "/api/v1/campaigns/{campaign}/sessions/{session}/notifications/revision",
            get(commands::revision),
        )
        .route(
            "/api/v1/campaigns/{campaign}/sessions/{session}/notifications/{id}/dismiss",
            post(dismiss),
        )
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: Uuid,
    pub sender_name: String,
    pub message: String,
    pub created_at: String,
}

#[derive(Serialize)]
struct Inbox {
    notifications: Vec<Notification>,
}

async fn list(
    State(pool): State<PgPool>,
    Path((campaign, session)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Inbox>> {
    let actor = auth::authenticate(&pool, &headers).await?;
    let current = outbox::sync(&pool, campaign, Some(session), actor.id, None).await?;
    Ok(Json(Inbox {
        notifications: current.notifications,
    }))
}

async fn inbox(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    session: Uuid,
    actor: Uuid,
) -> Result<Vec<Notification>> {
    let rows = sqlx::query_as::<_, (Uuid, String, String, String)>(
        r#"SELECT n.id, n.sender_name, n.message,
                  to_char(n.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
           FROM grimoria.notifications n
           JOIN grimoria.memberships m ON m.campaign_id = n.campaign_id
                AND m.account_id = n.recipient_id AND m.joined_at = n.recipient_joined_at
           JOIN grimoria.accounts a ON a.id = m.account_id
           JOIN grimoria.game_sessions s ON s.id = n.session_id AND s.campaign_id = n.campaign_id
           WHERE n.campaign_id = $1 AND n.session_id = $2 AND n.recipient_id = $3
             AND n.target_kind IS NULL AND n.dismissed_at IS NULL AND m.role = 'player' AND m.revoked_at IS NULL
             AND NOT a.suspended AND s.ended_at IS NULL
           ORDER BY n.created_at, n.id"#,
    )
    .bind(campaign)
    .bind(session)
    .bind(actor)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, sender_name, message, created_at)| Notification {
            id,
            sender_name,
            message,
            created_at,
        })
        .collect())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

async fn dismiss(
    State(pool): State<PgPool>,
    Path((campaign, session, id)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    body: std::result::Result<Json<Empty>, axum::extract::rejection::JsonRejection>,
) -> Result<StatusCode> {
    let Json(Empty {}) = body.map_err(|_| Problem::bad("Richiesta JSON non valida"))?;
    let mut tx = pool.begin().await?;
    let actor = auth::authenticate_in(&mut tx, &headers).await?;
    campaigns::require_live_in(&mut tx, campaign, session, actor.id).await?;
    let previous: Option<bool> = sqlx::query_scalar(
        "SELECT n.dismissed_at IS NOT NULL
         FROM grimoria.notifications n JOIN grimoria.memberships m ON m.campaign_id = n.campaign_id
              AND m.account_id = n.recipient_id AND m.joined_at = n.recipient_joined_at
         WHERE n.id = $1 AND n.campaign_id = $2 AND n.session_id = $3 AND n.recipient_id = $4
           AND n.target_kind IS NULL AND m.role = 'player' AND m.revoked_at IS NULL FOR UPDATE OF n",
    )
    .bind(id)
    .bind(campaign)
    .bind(session)
    .bind(actor.id)
    .fetch_optional(&mut *tx)
    .await?;
    if !previous.ok_or_else(Problem::missing)? {
        sqlx::query(
            "UPDATE grimoria.notifications SET dismissed_at = clock_timestamp() WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        outbox::notification_changed(&mut tx, campaign, actor.id).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Membership and the current session from the same authorized database snapshot.
async fn active_scope(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    actor: Uuid,
) -> Result<(String, Option<Uuid>)> {
    sqlx::query_as(
        "SELECT m.role, s.id FROM grimoria.memberships m
         JOIN grimoria.accounts a ON a.id = m.account_id
         LEFT JOIN grimoria.game_sessions s ON s.campaign_id = m.campaign_id AND s.ended_at IS NULL
         WHERE m.campaign_id = $1 AND m.account_id = $2 AND m.revoked_at IS NULL AND NOT a.suspended",
    )
    .bind(campaign)
    .bind(actor)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)
}

async fn read_transaction(pool: &PgPool) -> Result<Transaction<'_, Postgres>> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

fn query_value<T>(
    query: std::result::Result<Query<T>, axum::extract::rejection::QueryRejection>,
) -> Result<T> {
    query
        .map(|Query(value)| value)
        .map_err(|_| Problem::bad("Parametri non validi"))
}
