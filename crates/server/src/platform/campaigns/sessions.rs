use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    CampaignRole, Problem, Result, audit, authenticate_in, authorize_dm_write, changed,
    member_role_in,
};

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LiveSession {
    pub id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SessionCommand {}

/// Verifies that an authenticated account can access the given running session.
pub async fn require_live(
    db: &PgPool,
    campaign: Uuid,
    session: Uuid,
    account: Uuid,
) -> Result<String> {
    let role: CampaignRole = sqlx::query_scalar(
        "SELECT m.role FROM grimoria.game_sessions s
         JOIN grimoria.memberships m ON m.campaign_id = s.campaign_id
         JOIN grimoria.accounts a ON a.id = m.account_id
         WHERE s.campaign_id = $1 AND s.id = $2 AND s.ended_at IS NULL
           AND a.id = $3 AND m.revoked_at IS NULL AND NOT a.suspended",
    )
    .bind(campaign)
    .bind(session)
    .bind(account)
    .fetch_one(db)
    .await?;
    Ok(role.as_str().to_owned())
}

/// Keeps live session and membership authorization valid through transaction commit.
pub async fn require_live_in(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    session: Uuid,
    account: Uuid,
) -> Result<String> {
    let role = member_role_in(tx, campaign, account).await?;
    sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM grimoria.game_sessions
         WHERE campaign_id = $1 AND id = $2 AND ended_at IS NULL",
    )
    .bind(campaign)
    .bind(session)
    .fetch_one(&mut **tx)
    .await?;
    Ok(role.as_str().to_owned())
}

pub(super) async fn start(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(_): Json<SessionCommand>,
) -> Result<Json<LiveSession>> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    authorize_dm_write(&mut tx, campaign, actor.id).await?;
    if let Some(session) = sqlx::query_as(
        "SELECT id, started_at FROM grimoria.game_sessions
         WHERE campaign_id = $1 AND ended_at IS NULL",
    )
    .bind(campaign)
    .fetch_optional(&mut *tx)
    .await?
    {
        tx.commit().await?;
        return Ok(Json(session));
    }

    let id = Uuid::new_v4();
    let session = sqlx::query_as(
        "INSERT INTO grimoria.game_sessions (id, campaign_id, started_by)
         VALUES ($1, $2, $3) RETURNING id, started_at",
    )
    .bind(id)
    .bind(campaign)
    .bind(actor.id)
    .fetch_one(&mut *tx)
    .await?;
    audit(&mut tx, actor.id, Some(campaign), "session.started", id).await?;
    changed(&mut tx, campaign, "session.started").await?;
    tx.commit().await?;
    Ok(Json(session))
}

pub(super) async fn end(
    State(db): State<PgPool>,
    Path((campaign, session)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(_): Json<SessionCommand>,
) -> Result<StatusCode> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    authorize_dm_write(&mut tx, campaign, actor.id).await?;
    let updated = sqlx::query(
        "UPDATE grimoria.game_sessions SET ended_at = clock_timestamp(), ended_by = $3
         WHERE campaign_id = $1 AND id = $2 AND ended_at IS NULL",
    )
    .bind(campaign)
    .bind(session)
    .bind(actor.id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if updated == 0 {
        return Err(Problem::missing());
    }
    crate::platform::combat::close_session(&mut tx, campaign, session, actor.id).await?;
    audit(&mut tx, actor.id, Some(campaign), "session.ended", session).await?;
    changed(&mut tx, campaign, "session.ended").await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
