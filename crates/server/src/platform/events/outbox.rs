use axum::{
    Json,
    extract::{Path, Query, State, rejection::QueryRejection},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{
    Notification, Problem, Result, active_scope, auth, inbox, query_value, read_transaction,
};

use crate::platform::runtime_timing;

pub(crate) const WAKE_CHANNEL: &str = "grimoria_outbox";
const MAX_REPLAY_EVENTS: usize = 128;
pub(crate) const PROJECTION_CHANGED: &str = "projection.changed";
const NOTIFICATIONS_CHANGED: &str = "notifications.changed";

/// Record a campaign-wide invalidation. The kind must describe a change every
/// active member may learn about, with no private IDs or payloads.
pub async fn changed(tx: &mut Transaction<'_, Postgres>, campaign: Uuid, kind: &str) -> Result<()> {
    append(tx, campaign, None, kind).await
}

/// Record an invalidation visible only to the affected campaign member.
pub async fn changed_for(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    kind: &str,
) -> Result<()> {
    append(tx, campaign, Some(account), kind).await
}

/// Require an authorized snapshot for every active participant in this campaign.
pub async fn invalidate(tx: &mut Transaction<'_, Postgres>, campaign: Uuid) -> Result<()> {
    changed(tx, campaign, PROJECTION_CHANGED).await
}

/// Require an authorized snapshot for a single membership. Other viewers' cursors
/// and event lists are unaffected.
pub async fn invalidate_for(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
) -> Result<()> {
    changed_for(tx, campaign, account, PROJECTION_CHANGED).await
}

pub(super) async fn notification_changed(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
) -> Result<()> {
    append(tx, campaign, Some(account), NOTIFICATIONS_CHANGED).await
}

// The clock's row lock lives through commit. Consequently a reader observing
// sequence N cannot miss a transaction that will later commit at sequence < N.
// Lock the rows referenced by outbox foreign keys before the clock. Otherwise
// an instance-wide writer can wait on a campaign lock while its owner needs
// the clock to append and commit. Callers append after their domain mutations.
async fn append(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    recipient: Option<Uuid>,
    kind: &str,
) -> Result<()> {
    let cursor = Uuid::new_v4();
    let inserted = sqlx::query(
        "WITH campaign_scope AS (
            SELECT id FROM grimoria.campaigns WHERE id = $1 FOR KEY SHARE
         ), recipient_scope AS (
            SELECT m.account_id FROM grimoria.memberships m
            JOIN campaign_scope c ON c.id = m.campaign_id
            WHERE m.account_id = $3 FOR KEY SHARE OF m
         ), next_sequence AS (
            INSERT INTO grimoria.outbox_clocks AS clock (campaign_id, sequence)
              SELECT id, 1 FROM campaign_scope
              WHERE $3::uuid IS NULL OR EXISTS (SELECT 1 FROM recipient_scope)
            ON CONFLICT (campaign_id) DO UPDATE SET sequence = clock.sequence + 1
            RETURNING sequence
         ), appended AS (
            INSERT INTO grimoria.outbox_events (cursor, campaign_id, sequence, recipient_id, kind)
              SELECT $2, $1, sequence, $3, $4 FROM next_sequence
            RETURNING campaign_id, recipient_id
         )
         SELECT pg_notify($5, campaign_id::text || ':' || COALESCE(recipient_id::text, ''))
         FROM appended",
    )
    .bind(campaign)
    .bind(cursor)
    .bind(recipient)
    .bind(kind)
    .bind(WAKE_CHANNEL)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() != 1 {
        return Err(Problem::missing());
    }
    runtime_timing::cursor("outbox_appended", cursor, runtime_timing::now());
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveEvent {
    pub cursor: Uuid,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sync {
    pub mode: &'static str,
    pub cursor: Option<Uuid>,
    pub events: Vec<LiveEvent>,
    pub notifications: Vec<Notification>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CampaignSync {
    session_id: Option<Uuid>,
    sync: Sync,
}

#[derive(Deserialize)]
pub(super) struct CursorQuery {
    cursor: Option<Uuid>,
}

pub(super) async fn campaign_sync(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    query: std::result::Result<Query<CursorQuery>, QueryRejection>,
) -> Result<Json<CampaignSync>> {
    let cursor = query_value(query)?.cursor;
    let actor = auth::authenticate(&pool, &headers).await?;
    let mut tx = read_transaction(&pool).await?;
    let (_, session_id) = active_scope(&mut tx, campaign, actor.id).await?;
    let sync = load_sync(&mut tx, campaign, session_id, actor.id, cursor).await?;
    tx.commit().await?;
    Ok(Json(CampaignSync { session_id, sync }))
}

pub(super) async fn session_sync(
    State(pool): State<PgPool>,
    Path((campaign, session)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    query: std::result::Result<Query<CursorQuery>, QueryRejection>,
) -> Result<Json<Sync>> {
    let cursor = query_value(query)?.cursor;
    let actor = auth::authenticate(&pool, &headers).await?;
    Ok(Json(
        sync(&pool, campaign, Some(session), actor.id, cursor).await?,
    ))
}

/// Rebuild sync from committed state. Verify the campaign's expected session and
/// account's current access before consulting a caller-supplied cursor.
pub async fn sync(
    pool: &PgPool,
    campaign: Uuid,
    session: Option<Uuid>,
    actor: Uuid,
    cursor: Option<Uuid>,
) -> Result<Sync> {
    let mut tx = read_transaction(pool).await?;
    let (_, current_session) = active_scope(&mut tx, campaign, actor).await?;
    if current_session != session {
        return Err(Problem::missing());
    }
    let sync = load_sync(&mut tx, campaign, session, actor, cursor).await?;
    tx.commit().await?;
    Ok(sync)
}

async fn load_sync(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    session: Option<Uuid>,
    actor: Uuid,
    cursor: Option<Uuid>,
) -> Result<Sync> {
    let notifications = match session {
        Some(session) => inbox(tx, campaign, session, actor).await?,
        None => Vec::new(),
    };
    if let Some(cursor) = cursor
        && let Some(sequence) = visible_sequence(tx, campaign, actor, cursor).await?
    {
        let events = visible_events(tx, campaign, actor, sequence).await?;
        let can_replay = events.len() <= MAX_REPLAY_EVENTS
            && !events.iter().any(|event| {
                matches!(
                    event.kind.as_str(),
                    PROJECTION_CHANGED | "session.started" | "session.ended"
                )
            });
        if can_replay {
            let cursor = events.last().map_or(cursor, |event| event.cursor);
            return Ok(Sync {
                mode: "replay",
                cursor: Some(cursor),
                events,
                notifications,
            });
        }
    }
    Ok(Sync {
        mode: "snapshot",
        cursor: latest_visible_cursor(tx, campaign, actor).await?,
        events: Vec::new(),
        notifications,
    })
}

async fn visible_sequence(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    actor: Uuid,
    cursor: Uuid,
) -> Result<Option<i64>> {
    Ok(sqlx::query_scalar(
        "SELECT e.sequence FROM grimoria.outbox_events e
         JOIN grimoria.memberships m ON m.campaign_id = e.campaign_id AND m.account_id = $2
         WHERE e.campaign_id = $1 AND e.cursor = $3
           AND (e.recipient_id IS NULL OR e.recipient_id = $2)
           AND e.created_at >= m.joined_at AND e.created_at >= now() - interval '24 hours'",
    )
    .bind(campaign)
    .bind(actor)
    .bind(cursor)
    .fetch_optional(&mut **tx)
    .await?)
}

async fn visible_events(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    actor: Uuid,
    after: i64,
) -> Result<Vec<LiveEvent>> {
    // Merge independently indexed public and private streams. The replay budget
    // only counts events visible to this recipient.
    let rows = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT cursor, kind FROM (
            (SELECT cursor, kind, sequence FROM grimoria.outbox_events
             WHERE campaign_id = $1 AND recipient_id IS NULL AND sequence > $3
             ORDER BY sequence LIMIT $4)
            UNION ALL
            (SELECT cursor, kind, sequence FROM grimoria.outbox_events
             WHERE campaign_id = $1 AND recipient_id = $2 AND sequence > $3
             ORDER BY sequence LIMIT $4)
         ) visible ORDER BY sequence LIMIT $4",
    )
    .bind(campaign)
    .bind(actor)
    .bind(after)
    .bind((MAX_REPLAY_EVENTS + 1) as i64)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(cursor, kind)| LiveEvent { cursor, kind })
        .collect())
}

async fn latest_visible_cursor(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    actor: Uuid,
) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar(
        "WITH membership AS (
            SELECT joined_at FROM grimoria.memberships WHERE campaign_id = $1 AND account_id = $2
         )
         SELECT cursor FROM (
            (SELECT cursor, sequence FROM grimoria.outbox_events
             WHERE campaign_id = $1 AND recipient_id IS NULL
               AND created_at >= (SELECT joined_at FROM membership)
             ORDER BY sequence DESC LIMIT 1)
            UNION ALL
            (SELECT cursor, sequence FROM grimoria.outbox_events
             WHERE campaign_id = $1 AND recipient_id = $2
               AND created_at >= (SELECT joined_at FROM membership)
             ORDER BY sequence DESC LIMIT 1)
         ) visible ORDER BY sequence DESC LIMIT 1",
    )
    .bind(campaign)
    .bind(actor)
    .fetch_optional(&mut **tx)
    .await?)
}
