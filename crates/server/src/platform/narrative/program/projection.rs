use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, types::Json as DbJson};
use time::OffsetDateTime;
use uuid::Uuid;

use super::super::{
    Actor, PROGRAM_CHANGED, Page, Problem, Result, Tx, changed,
    content::{Content, ContentView, Kind},
    input, narrative_notices, page_limit, query, require_dm, search_text,
};
use crate::platform::game;

#[derive(Clone, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::narrative) struct Receipt {
    #[serde(with = "time::serde::rfc3339")]
    sent_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    delivered_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    read_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    revealed_at: Option<OffsetDateTime>,
    pinned: bool,
}

#[derive(FromRow)]
struct PublicationRow {
    id: Uuid,
    document_id: Uuid,
    revision_id: Uuid,
    session_id: Option<Uuid>,
    created_at: OffsetDateTime,
    notice: DbJson<narrative_notices::NoticePolicy>,
    content: DbJson<Content>,
    delivered_at: Option<OffsetDateTime>,
    read_at: Option<OffsetDateTime>,
    revealed_at: Option<OffsetDateTime>,
    pinned: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::narrative) struct Publication {
    id: Uuid,
    document_id: Uuid,
    revision_id: Uuid,
    session_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    notice: narrative_notices::NoticePolicy,
    content: ContentView,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    playbacks: Vec<super::playback::Playback>,
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt: Option<Receipt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recipients: Option<Vec<PublicationRecipient>>,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct PublicationRecipient {
    #[serde(skip_serializing)]
    publication_id: Uuid,
    account_id: Uuid,
    character_id: Option<Uuid>,
    name: String,
    current: bool,
    hidden: bool,
    revoked: bool,
    accessible: bool,
    #[sqlx(json)]
    receipt: ReceiptJson,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ReceiptJson {
    sent_at: String,
    delivered_at: Option<String>,
    read_at: Option<String>,
    revealed_at: Option<String>,
    pinned: bool,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct AudienceOption {
    account_id: Uuid,
    character_id: Option<Uuid>,
    name: String,
    account_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    illustration_url: Option<String>,
    current_publication_id: Option<Uuid>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::narrative) struct Overview {
    membership_epoch: Uuid,
    active_character_id: Option<Uuid>,
    session_id: Option<Uuid>,
    program_revision: i64,
    current: Option<Publication>,
    recipients: Vec<AudienceOption>,
    programs: Vec<Publication>,
}

pub(in crate::platform::narrative) async fn overview(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Overview>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    let session_id = game::live_session(&mut tx, campaign).await?;
    // Keep an overview on one Program revision. The player projection does
    // not expose the campaign revision or changes to independent audiences.
    let revision = sqlx::query_scalar(
        "SELECT revision FROM grimoria.narrative_program_revisions
         WHERE campaign_id = $1 FOR SHARE",
    )
    .bind(campaign)
    .fetch_optional(&mut *tx)
    .await?
    .unwrap_or(0);
    let mut result = Overview {
        membership_epoch: actor.membership_epoch,
        active_character_id: None,
        session_id,
        program_revision: if actor.is_dm { revision } else { 0 },
        current: None,
        recipients: Vec::new(),
        programs: Vec::new(),
    };
    if actor.is_dm {
        result.recipients = selectable_audience(&mut tx, campaign).await?;
        let ids: Vec<_> = result
            .recipients
            .iter()
            .filter_map(|row| row.current_publication_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        if !ids.is_empty() {
            let sql = concat!(
                include_str!("publications.sql"),
                "AND p.id = ANY($5) ORDER BY p.created_at DESC,p.id DESC"
            );
            let rows = sqlx::query_as(sql)
                .bind(campaign)
                .bind(actor.account_id)
                .bind(true)
                .bind(false)
                .bind(&ids)
                .fetch_all(&mut *tx)
                .await?;
            let mut audience = publication_audience(&mut tx, campaign, &ids).await?;
            for row in rows {
                let row: PublicationRow = row;
                let id = row.id;
                result.programs.push(
                    project(&mut tx, campaign, &actor, row, false, audience.remove(&id)).await?,
                );
            }
        }
    } else {
        result.active_character_id =
            lock_player_character(&mut tx, campaign, actor.account_id).await?;
        let sql = concat!(include_str!("publications.sql"), "AND t.is_current");
        let row = sqlx::query_as(sql)
            .bind(campaign)
            .bind(actor.account_id)
            .bind(false)
            .bind(true)
            .fetch_optional(&mut *tx)
            .await?;
        if let Some(row) = row {
            result.current = Some(project(&mut tx, campaign, &actor, row, true, None).await?);
        }
    }
    tx.commit().await?;
    Ok(Json(result))
}

async fn lock_player_character(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM grimoria.characters
         WHERE campaign_id = $1 AND account_id = $2 AND status = 'active' FOR SHARE",
    )
    .bind(campaign)
    .bind(account)
    .fetch_optional(&mut **tx)
    .await?)
}

async fn selectable_audience(tx: &mut Tx<'_>, campaign: Uuid) -> Result<Vec<AudienceOption>> {
    Ok(sqlx::query_as(
        "SELECT m.account_id,c.id AS character_id,COALESCE(c.name,a.name) AS name,
                a.name AS account_name,t.publication_id AS current_publication_id,
                '/api/v1/campaigns/' || m.campaign_id || '/people/illustrations/' || i.token
                    AS illustration_url
         FROM grimoria.memberships m
         JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
         LEFT JOIN grimoria.characters c ON c.campaign_id = m.campaign_id
             AND c.account_id = m.account_id AND c.status = 'active'
         LEFT JOIN grimoria.character_illustrations i ON i.campaign_id = c.campaign_id
             AND i.character_id = c.id AND i.uploaded_by = c.account_id
         LEFT JOIN grimoria.narrative_visible_targets t ON t.campaign_id = m.campaign_id
             AND t.account_id = m.account_id AND t.is_current
         WHERE m.campaign_id = $1 AND m.role = 'player' AND m.revoked_at IS NULL
         ORDER BY lower(COALESCE(c.name,a.name)),m.account_id",
    )
    .bind(campaign)
    .fetch_all(&mut **tx)
    .await?)
}

async fn publication_audience(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, Vec<PublicationRecipient>>> {
    let rows: Vec<PublicationRecipient> = sqlx::query_as(
        "SELECT t.publication_id,t.account_id,t.character_id,COALESCE(c.name,a.name) AS name,
                t.is_current AND visible.account_id IS NOT NULL AS current,
                t.hidden_at IS NOT NULL AS hidden,t.revoked_at IS NOT NULL AS revoked,
                visible.account_id IS NOT NULL AS accessible,
                jsonb_build_object('sentAt',p.created_at,'deliveredAt',t.delivered_at,
                    'readAt',t.read_at,'revealedAt',t.revealed_at,'pinned',t.pinned) AS receipt
         FROM grimoria.narrative_targets t
         JOIN grimoria.narrative_publications p ON (p.campaign_id,p.id) = (t.campaign_id,t.publication_id)
         JOIN grimoria.accounts a ON a.id = t.account_id
         LEFT JOIN grimoria.characters c ON (c.campaign_id,c.id) = (t.campaign_id,t.character_id)
         LEFT JOIN grimoria.narrative_visible_targets visible
            ON (visible.publication_id,visible.account_id) = (t.publication_id,t.account_id)
         WHERE t.campaign_id = $1 AND t.publication_id = ANY($2)
         ORDER BY lower(COALESCE(c.name,a.name)),t.account_id",
    )
    .bind(campaign)
    .bind(ids)
    .fetch_all(&mut **tx)
    .await?;
    let mut result: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for row in rows {
        result.entry(row.publication_id).or_default().push(row);
    }
    Ok(result)
}

async fn project(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    row: PublicationRow,
    details: bool,
    recipients: Option<Vec<PublicationRecipient>>,
) -> Result<Publication> {
    let receipt = row.pinned.map(|pinned| Receipt {
        sent_at: row.created_at,
        delivered_at: row.delivered_at,
        read_at: row.read_at,
        revealed_at: row.revealed_at,
        pinned,
    });
    let playbacks = if row.content.0.sequence.is_some() && (details || recipients.is_some()) {
        super::playback::project(tx, campaign, row.id, actor).await?
    } else {
        Vec::new()
    };
    let content = row
        .content
        .0
        .project(tx, campaign, actor, details || !playbacks.is_empty())
        .await?;
    Ok(Publication {
        id: row.id,
        document_id: row.document_id,
        revision_id: row.revision_id,
        session_id: row.session_id,
        created_at: row.created_at,
        notice: row.notice.0,
        content,
        playbacks,
        receipt,
        recipients,
    })
}

pub(in crate::platform::narrative) async fn publication(
    State(pool): State<PgPool>,
    Path((campaign, publication)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Publication>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        lock_player_character(&mut tx, campaign, actor.account_id).await?;
    }
    let sql = concat!(include_str!("publications.sql"), "AND p.id = $5");
    let row = sqlx::query_as(sql)
        .bind(campaign)
        .bind(actor.account_id)
        .bind(actor.is_dm)
        .bind(true)
        .bind(publication)
        .fetch_one(&mut *tx)
        .await?;
    let recipients = if actor.is_dm {
        Some(
            publication_audience(&mut tx, campaign, &[publication])
                .await?
                .remove(&publication)
                .unwrap_or_default(),
        )
    } else {
        None
    };
    let result = project(&mut tx, campaign, &actor, row, true, recipients).await?;
    tx.commit().await?;
    Ok(Json(result))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::narrative) struct InventoryQuery {
    q: Option<String>,
    kind: Option<Kind>,
    session_id: Option<Uuid>,
    before: Option<Uuid>,
    limit: Option<i64>,
    pinned: Option<bool>,
    unread: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::narrative) struct PublicationsQuery {
    q: Option<String>,
    document_id: Option<Uuid>,
    revision_id: Option<Uuid>,
    session_id: Option<Uuid>,
    before: Option<Uuid>,
    limit: Option<i64>,
}

pub(in crate::platform::narrative) async fn publications(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    filters: std::result::Result<Query<PublicationsQuery>, QueryRejection>,
) -> Result<Json<Page<Publication>>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    require_dm(&actor)?;
    let filters = query(filters)?;
    let limit = page_limit(filters.limit)?;
    let search = search_text(filters.q.as_deref())?;
    let sql = concat!(
        include_str!("publications.sql"),
        "         AND ($5::uuid IS NULL OR r.document_id = $5)
         AND ($6::uuid IS NULL OR p.revision_id = $6)
         AND ($7::uuid IS NULL OR p.session_id = $7)
         AND ($8 = '' OR strpos(lower(r.content->>'title'),lower($8)) > 0)
         AND ($9::uuid IS NULL OR (p.created_at,p.id) < (
             SELECT pv.created_at,pv.id FROM grimoria.narrative_publications pv
             WHERE pv.campaign_id = p.campaign_id AND pv.id = $9
         ))
         ORDER BY p.created_at DESC,p.id DESC LIMIT $10"
    );
    let rows = sqlx::query_as(sql)
        .bind(campaign)
        .bind(actor.account_id)
        .bind(true)
        .bind(false)
        .bind(filters.document_id)
        .bind(filters.revision_id)
        .bind(filters.session_id)
        .bind(search)
        .bind(filters.before)
        .bind(limit + 1)
        .fetch_all(&mut *tx)
        .await?;
    let page = project_page(&mut tx, campaign, &actor, rows, limit).await?;
    tx.commit().await?;
    Ok(Json(page))
}

pub(in crate::platform::narrative) async fn inventory(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    filters: std::result::Result<Query<InventoryQuery>, QueryRejection>,
) -> Result<Json<Page<Publication>>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    if actor.is_dm {
        return Err(Problem::forbidden());
    }
    lock_player_character(&mut tx, campaign, actor.account_id).await?;
    let filters = query(filters)?;
    let limit = page_limit(filters.limit)?;
    let search = search_text(filters.q.as_deref())?;
    // The cursor itself must still be visible to this player.
    let sql = concat!(include_str!("publications.sql"), "
         AND p.archived_by_default
         AND ($5::text IS NULL OR r.content->>'kind' = $5)
         AND ($6 = '' OR
              strpos(lower(concat_ws(' ',r.content->>'title',r.content->>'markdown')), lower($6)) > 0)
         AND ($7::uuid IS NULL OR p.session_id = $7)
         AND ($8::bool IS NULL OR t.pinned = $8)
         AND ($9::bool IS NULL OR (t.read_at IS NULL) = $9)
         AND ($10::uuid IS NULL OR (p.created_at,p.id) < (
             SELECT pv.created_at,pv.id FROM grimoria.narrative_publications pv
             JOIN grimoria.narrative_visible_targets tv
                 ON (tv.campaign_id,tv.publication_id,tv.account_id) = (pv.campaign_id,pv.id,$2)
             WHERE pv.campaign_id = p.campaign_id AND pv.id = $10
         ))
         ORDER BY p.created_at DESC,p.id DESC LIMIT $11");
    let rows = sqlx::query_as(sql)
        .bind(campaign)
        .bind(actor.account_id)
        .bind(false)
        .bind(false)
        .bind(filters.kind.map(Kind::as_str))
        .bind(search)
        .bind(filters.session_id)
        .bind(filters.pinned)
        .bind(filters.unread)
        .bind(filters.before)
        .bind(limit + 1)
        .fetch_all(&mut *tx)
        .await?;
    let page = project_page(&mut tx, campaign, &actor, rows, limit).await?;
    tx.commit().await?;
    Ok(Json(page))
}

async fn project_page(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    mut rows: Vec<PublicationRow>,
    limit: i64,
) -> Result<Page<Publication>> {
    let next_cursor = if rows.len() > limit as usize {
        rows.pop();
        rows.last().map(|row| row.id)
    } else {
        None
    };
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(project(tx, campaign, actor, row, false, None).await?);
    }
    Ok(Page { items, next_cursor })
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    started_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    ended_at: Option<OffsetDateTime>,
}

#[derive(Serialize)]
pub(in crate::platform::narrative) struct Sessions {
    sessions: Vec<Session>,
}

pub(in crate::platform::narrative) async fn sessions(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Sessions>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        lock_player_character(&mut tx, campaign, actor.account_id).await?;
    }
    let sessions = sqlx::query_as(
        "SELECT s.id,s.started_at,s.ended_at FROM grimoria.game_sessions s
         WHERE s.campaign_id = $1 AND ($3 OR EXISTS (
             SELECT FROM grimoria.narrative_publications p JOIN grimoria.narrative_visible_targets t
                  ON (t.campaign_id,t.publication_id,t.account_id) = (p.campaign_id,p.id,$2)
             WHERE p.campaign_id = s.campaign_id AND p.session_id = s.id
         ))
         ORDER BY s.started_at DESC,s.id LIMIT 100",
    )
    .bind(campaign)
    .bind(actor.account_id)
    .bind(actor.is_dm)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(Sessions { sessions }))
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ReceiptState {
    Delivered,
    Read,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::platform::narrative) struct ReceiptRequest {
    state: Option<ReceiptState>,
    pinned: Option<bool>,
}

#[derive(FromRow)]
struct LockedReceipt {
    #[sqlx(flatten)]
    receipt: Receipt,
    read_clock: OffsetDateTime,
}

pub(in crate::platform::narrative) async fn receipt(
    State(pool): State<PgPool>,
    Path((campaign, publication)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    body: std::result::Result<Json<ReceiptRequest>, JsonRejection>,
) -> Result<Json<Receipt>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    if actor.is_dm {
        return Err(Problem::forbidden());
    }
    let request = input(body)?;
    if request.state.is_none() && request.pinned.is_none() {
        return Err(Problem::bad("Seleziona un aggiornamento della ricevuta."));
    }
    lock_player_character(&mut tx, campaign, actor.account_id).await?;
    let LockedReceipt { receipt: before, read_clock } = sqlx::query_as(
        "SELECT p.created_at AS sent_at,t.delivered_at,t.read_at,t.revealed_at,t.pinned,
                clock_timestamp() AS read_clock
         FROM grimoria.narrative_targets t
         JOIN grimoria.narrative_publications p ON (p.campaign_id,p.id) = (t.campaign_id,t.publication_id)
         WHERE t.campaign_id = $1 AND t.account_id = $2 AND t.publication_id = $3
           AND t.hidden_at IS NULL AND t.revoked_at IS NULL
           AND EXISTS (
             SELECT FROM grimoria.narrative_visible_targets v
             WHERE (v.publication_id,v.account_id) = (t.publication_id,t.account_id)
           )
         FOR UPDATE OF t",
    )
    .bind(campaign)
    .bind(actor.account_id)
    .bind(publication)
    .fetch_one(&mut *tx)
    .await?;
    let reading = matches!(request.state, Some(ReceiptState::Read));
    let after = Receipt {
        sent_at: before.sent_at,
        delivered_at: before.delivered_at.or(request.state.map(|_| read_clock)),
        read_at: before.read_at.or(reading.then_some(read_clock)),
        pinned: request.pinned.unwrap_or(before.pinned),
        revealed_at: before.revealed_at,
    };
    if before.delivered_at != after.delivered_at
        || before.read_at != after.read_at
        || before.pinned != after.pinned
    {
        sqlx::query(
            "UPDATE grimoria.narrative_targets
             SET delivered_at = $4, read_at = $5, pinned = $6
             WHERE campaign_id = $1 AND account_id = $2 AND publication_id = $3",
        )
        .bind(campaign)
        .bind(actor.account_id)
        .bind(publication)
        .bind(after.delivered_at)
        .bind(after.read_at)
        .bind(after.pinned)
        .execute(&mut *tx)
        .await?;
        if reading {
            narrative_notices::mark_target_read(
                &mut tx,
                campaign,
                actor.account_id,
                "publication",
                publication,
            )
            .await?;
        }
        changed(&mut tx, campaign, &[actor.account_id], PROGRAM_CHANGED).await?;
    }
    tx.commit().await?;
    Ok(Json(after))
}
