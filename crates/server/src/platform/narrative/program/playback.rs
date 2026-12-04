mod devices;
mod finish;

use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use super::{
    Actor, Mutation, PROGRAM_CHANGED, Problem, Result, Tx, advance_program, changed, game, input,
    narrative_notices, stored,
};

pub(in crate::platform::narrative) use devices::{devices, report};
pub use finish::work_playback;

const START_LEAD_MS: i64 = 750;
const SERVER_CLOCK_SQL: &str = "SELECT floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint";

async fn now(tx: &mut Tx<'_>) -> Result<i64> {
    Ok(sqlx::query_scalar(SERVER_CLOCK_SQL)
        .fetch_one(&mut **tx)
        .await?)
}

pub(in crate::platform::narrative) async fn clock(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, _) = narrative_notices::begin(&pool, &headers, campaign).await?;
    let server = now(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"serverMs":server})))
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
enum Status {
    Preparing,
    Playing,
    Paused,
    Ended,
}

#[derive(Clone, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::narrative) struct Playback {
    id: Uuid,
    revision: i64,
    #[serde(skip_serializing_if = "is_zero")]
    program_revision: i64,
    status: Status,
    position_ms: i64,
    anchor_server_ms: Option<i64>,
    duration_ms: i64,
    #[serde(skip)]
    hold: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[sqlx(default)]
    account_ids: Vec<Uuid>,
}

fn is_zero(revision: &i64) -> bool {
    *revision == 0
}

impl Playback {
    fn position(&self, server_ms: i64) -> i64 {
        let elapsed = self
            .anchor_server_ms
            .map_or(0, |anchor| (server_ms - anchor).max(0));
        (self.position_ms + elapsed).min(self.duration_ms)
    }

    fn due(&self, server_ms: i64) -> bool {
        self.status == Status::Playing && self.position(server_ms) == self.duration_ms
    }
}

pub(super) async fn create(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    publication: Uuid,
    revision: i64,
    duration: i64,
    hold: bool,
) -> Result<Uuid> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.narrative_playbacks
           (id,campaign_id,publication_id,revision,program_revision,status,position_ms,duration_ms,hold)
         VALUES ($1,$2,$3,1,$4,'preparing',0,$5,$6)",
    )
    .bind(id).bind(campaign).bind(publication).bind(revision).bind(duration).bind(hold)
    .execute(&mut **tx).await?;
    Ok(id)
}

pub(super) async fn project(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    publication: Uuid,
    actor: &Actor,
) -> Result<Vec<Playback>> {
    Ok(sqlx::query_as(
        "SELECT b.id,b.revision,b.status,b.position_ms,b.anchor_server_ms,b.duration_ms,b.hold,
                CASE WHEN $3 THEN b.program_revision ELSE 0 END AS program_revision,
                CASE WHEN $3 THEN array_agg(t.account_id ORDER BY t.account_id)
                         ELSE ARRAY[]::uuid[] END AS account_ids
         FROM grimoria.narrative_playbacks b
         JOIN grimoria.narrative_visible_targets t ON t.playback_id = b.id AND t.is_current
         WHERE b.campaign_id=$1 AND b.publication_id=$2 AND ($3 OR t.account_id=$4)
         GROUP BY b.id ORDER BY b.id",
    )
    .bind(campaign)
    .bind(publication)
    .bind(actor.is_dm)
    .bind(actor.account_id)
    .fetch_all(&mut **tx)
    .await?)
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Action {
    Play,
    Pause,
    Seek,
    End,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::narrative) struct Request {
    #[serde(flatten)]
    command: game::CommandMeta,
    expected_membership_epoch: Uuid,
    expected_program_revision: i64,
    expected_playback_revision: i64,
    action: Action,
    position_ms: Option<i64>,
    account_ids: Option<Vec<Uuid>>,
}

pub(in crate::platform::narrative) async fn control(
    State(pool): State<PgPool>,
    Path((campaign, publication, instance)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    body: std::result::Result<Json<Request>, JsonRejection>,
) -> Result<Json<Mutation>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    crate::platform::narrative::require_dm(&actor)?;
    let request = input(body)?;
    let result = control_tx(&mut tx, campaign, publication, instance, &actor, request).await?;
    tx.commit().await?;
    Ok(Json(result))
}

pub(in crate::platform::narrative) async fn control_tx(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    publication: Uuid,
    instance: Uuid,
    actor: &Actor,
    request: Request,
) -> Result<Mutation> {
    super::super::require_dm(actor)?;
    game::require_enrollment(actor, request.expected_membership_epoch)?;
    if let Some(result) = game::reserve(
        tx,
        campaign,
        actor,
        &request.command,
        "narrative.playback.control",
        &(publication, instance, &request),
    )
    .await?
    {
        return stored(result).map(|Json(value)| value);
    }
    let program_revision = advance_program(tx, campaign, request.expected_program_revision).await?;
    let original = locked(tx, campaign, publication, instance).await?;
    if request.expected_playback_revision != original.revision {
        return Err(Problem::conflict(
            "La riproduzione è cambiata. Aggiorna il Program.",
        ));
    }
    let active = targets(tx, instance).await?;
    let accounts = select_accounts(&active, request.account_ids.as_deref())?;
    let server_ms = now(tx).await?;
    let (kind, mut next) = transition(&original, &request, server_ms)?;
    next.program_revision = program_revision;
    if accounts.len() != active.len() {
        next.id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO grimoria.narrative_playbacks
               (id,campaign_id,publication_id,revision,program_revision,status,
                position_ms,anchor_server_ms,duration_ms,hold)
             SELECT $1,campaign_id,publication_id,revision,program_revision,status,
                position_ms,anchor_server_ms,duration_ms,hold
             FROM grimoria.narrative_playbacks WHERE id=$2",
        )
        .bind(next.id)
        .bind(instance)
        .execute(&mut **tx)
        .await?;
        sqlx::query("UPDATE grimoria.narrative_targets SET playback_id=$1 WHERE playback_id=$2 AND is_current AND account_id=ANY($3)")
            .bind(next.id).bind(instance).bind(&accounts).execute(&mut **tx).await?;
    }
    save(tx, &next).await?;
    if matches!(request.action, Action::End) {
        sqlx::query("UPDATE grimoria.narrative_playbacks SET completion='interrupted' WHERE id=$1")
            .bind(next.id)
            .execute(&mut **tx)
            .await?;
        finish::release(tx, campaign, publication, next.id, false, &accounts).await?;
    }
    record(
        tx,
        campaign,
        publication,
        Some(actor.account_id),
        Some(request.command.command_id),
        kind,
        &next,
        &accounts,
    )
    .await?;
    let result = Mutation {
        id: next.id,
        program_revision,
    };
    game::complete(tx, campaign, actor, &request.command, &result).await?;
    changed(tx, campaign, &accounts, PROGRAM_CHANGED).await?;
    Ok(result)
}

fn select_accounts(active: &BTreeSet<Uuid>, subset: Option<&[Uuid]>) -> Result<Vec<Uuid>> {
    if active.is_empty() {
        return Err(Problem::missing());
    }
    if let Some(supplied) = subset {
        let selected: BTreeSet<_> = supplied.iter().copied().collect();
        if selected.is_empty() || selected.len() != supplied.len() || !selected.is_subset(active) {
            return Err(Problem::conflict(
                "Il pubblico attivo della riproduzione è cambiato.",
            ));
        }
        Ok(selected.into_iter().collect())
    } else {
        Ok(active.iter().copied().collect())
    }
}

fn transition(
    original: &Playback,
    request: &Request,
    server_ms: i64,
) -> Result<(&'static str, Playback)> {
    let mut next = original.clone();
    next.revision += 1;
    next.position_ms = original.position(server_ms);
    let expired = original.due(server_ms);
    let kind = match (request.action, original.status, request.position_ms) {
        (Action::Play, Status::Preparing | Status::Paused, None) => {
            next.status = Status::Playing;
            next.anchor_server_ms = Some(server_ms + START_LEAD_MS);
            if original.status == Status::Preparing {
                "narrative.playback.started"
            } else {
                "narrative.playback.resumed"
            }
        }
        (Action::Pause, Status::Playing, None) if !expired => {
            next.status = Status::Paused;
            next.anchor_server_ms = None;
            "narrative.playback.paused"
        }
        (Action::Seek, Status::Preparing | Status::Paused | Status::Playing, Some(position))
            if !expired && (0..=original.duration_ms).contains(&position) =>
        {
            next.position_ms = position;
            next.anchor_server_ms = (next.status == Status::Playing).then_some(server_ms);
            "narrative.playback.seek"
        }
        (Action::End, _, None) => {
            next.status = Status::Ended;
            next.anchor_server_ms = None;
            "narrative.playback.stopped"
        }
        _ => {
            return Err(Problem::conflict(
                "Comando non disponibile nella posizione o nello stato attuale.",
            ));
        }
    };
    Ok((kind, next))
}

async fn locked(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    publication: Uuid,
    instance: Uuid,
) -> Result<Playback> {
    Ok(sqlx::query_as(
        "SELECT * FROM grimoria.narrative_playbacks WHERE campaign_id=$1 AND publication_id=$2 AND id=$3 FOR UPDATE",
    ).bind(campaign).bind(publication).bind(instance).fetch_one(&mut **tx).await?)
}

async fn targets(tx: &mut Tx<'_>, instance: Uuid) -> Result<BTreeSet<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT account_id FROM grimoria.narrative_visible_targets WHERE playback_id=$1 AND is_current",
    ).bind(instance).fetch_all(&mut **tx).await?.into_iter().collect())
}

async fn save(tx: &mut Tx<'_>, next: &Playback) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.narrative_playbacks SET revision=$2,program_revision=$3,status=$4,
         position_ms=$5,anchor_server_ms=$6 WHERE id=$1",
    )
    .bind(next.id)
    .bind(next.revision)
    .bind(next.program_revision)
    .bind(next.status)
    .bind(next.position_ms)
    .bind(next.anchor_server_ms)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn record(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    publication: Uuid,
    actor: Option<Uuid>,
    command: Option<Uuid>,
    kind: &'static str,
    playback: &Playback,
    accounts: &[Uuid],
) -> Result<()> {
    let (session_id, revision_id): (Option<Uuid>, Uuid) = sqlx::query_as(
        "SELECT session_id,revision_id FROM grimoria.narrative_publications WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign)
    .bind(publication)
    .fetch_one(&mut **tx)
    .await?;
    game::record_event_as(tx, campaign, actor, game::GameEvent {
        kind,
        session_id,
        character_id: None,
        command_id: command,
        before: Value::Null,
        after: json!({"publicationId":publication,"revisionId":revision_id,"playback":playback,"accountIds":accounts}),
        disclosure: None,
    }).await?;
    Ok(())
}
