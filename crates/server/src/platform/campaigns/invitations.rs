use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    Campaign, CampaignRole, Problem, Result, audit, authenticate, authenticate_in,
    authorize_dm_write, campaign_view, changed, invalidate_for, lock_campaign, member_role_in,
};
use crate::platform::auth::{new_token, token_hash};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NewInvite {
    role: CampaignRole,
    max_uses: Option<i32>,
    expires_in_hours: Option<i32>,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Invite {
    id: Uuid,
    role: CampaignRole,
    max_uses: i32,
    uses: i32,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: OffsetDateTime,
    revoked: bool,
}

#[derive(Serialize)]
pub(super) struct CreatedInvite {
    invite: Invite,
    token: String,
}

#[derive(Serialize)]
pub(super) struct Invites {
    invites: Vec<Invite>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AcceptInvite {
    token: String,
}

pub(super) async fn list(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Invites>> {
    let actor = authenticate(&db, &headers).await?;
    let mut tx = db.begin().await?;
    member_role_in(&mut tx, campaign, actor.id)
        .await?
        .require_dm()?;
    let invites = sqlx::query_as(
        "SELECT id, role, max_uses, uses, expires_at, revoked_at IS NOT NULL AS revoked
         FROM grimoria.campaign_invites WHERE campaign_id = $1
         ORDER BY created_at DESC, id",
    )
    .bind(campaign)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(Invites { invites }))
}

pub(super) async fn create(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<NewInvite>,
) -> Result<(StatusCode, Json<CreatedInvite>)> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    let max_uses = input.max_uses.unwrap_or(1);
    let hours = input.expires_in_hours.unwrap_or(168);
    if !(1..=100).contains(&max_uses) || !(1..=720).contains(&hours) {
        return Err(Problem::bad(
            "Scegli da 1 a 100 utilizzi e una validità da 1 a 720 ore.",
        ));
    }

    let id = Uuid::new_v4();
    let token = new_token();
    authorize_dm_write(&mut tx, campaign, actor.id).await?;
    let invite = sqlx::query_as(
        "INSERT INTO grimoria.campaign_invites
             (id, campaign_id, created_by, token_hash, role, max_uses, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, clock_timestamp() + $7::integer * interval '1 hour')
         RETURNING id, role, max_uses, uses, expires_at, false AS revoked",
    )
    .bind(id)
    .bind(campaign)
    .bind(actor.id)
    .bind(token_hash(&token))
    .bind(input.role)
    .bind(max_uses)
    .bind(hours)
    .fetch_one(&mut *tx)
    .await?;
    audit(
        &mut tx,
        actor.id,
        Some(campaign),
        "campaign.invite.created",
        id,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(CreatedInvite { invite, token })))
}

pub(super) async fn revoke(
    State(db): State<PgPool>,
    Path((campaign, invite)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<StatusCode> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    authorize_dm_write(&mut tx, campaign, actor.id).await?;
    let updated = sqlx::query(
        "UPDATE grimoria.campaign_invites SET revoked_at = clock_timestamp()
         WHERE campaign_id = $1 AND id = $2 AND revoked_at IS NULL",
    )
    .bind(campaign)
    .bind(invite)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if updated == 0 {
        return Err(Problem::missing());
    }
    audit(
        &mut tx,
        actor.id,
        Some(campaign),
        "campaign.invite.revoked",
        invite,
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn accept(
    State(db): State<PgPool>,
    headers: HeaderMap,
    Json(input): Json<AcceptInvite>,
) -> Result<Json<Campaign>> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    if input.token.len() != 64 || !input.token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(Problem::missing());
    }

    let hash = token_hash(&input.token);
    let campaign: Uuid = sqlx::query_scalar(
        "SELECT campaign_id FROM grimoria.campaign_invites WHERE token_hash = $1",
    )
    .bind(&hash)
    .fetch_one(&mut *tx)
    .await?;
    // Use the same lock order as invite revocation, then recheck availability after waiting.
    lock_campaign(&mut tx, campaign, true).await?;
    let role: CampaignRole = sqlx::query_scalar(
        "UPDATE grimoria.campaign_invites i SET uses = i.uses + 1
         WHERE i.campaign_id = $1 AND i.token_hash = $2 AND i.revoked_at IS NULL
           AND i.expires_at > clock_timestamp() AND i.uses < i.max_uses
           AND NOT EXISTS (
               SELECT 1 FROM grimoria.memberships m
               WHERE m.campaign_id = i.campaign_id AND m.account_id = $3
                 AND m.revoked_at >= i.created_at
           )
         RETURNING i.role",
    )
    .bind(campaign)
    .bind(hash)
    .bind(actor.id)
    .fetch_one(&mut *tx)
    .await?;

    let inserted = sqlx::query(
        "INSERT INTO grimoria.memberships (campaign_id, account_id, role)
         VALUES ($1, $2, $3)
         ON CONFLICT (campaign_id, account_id) DO UPDATE
         SET role = EXCLUDED.role, joined_at = clock_timestamp(), revoked_at = NULL
         WHERE grimoria.memberships.revoked_at IS NOT NULL",
    )
    .bind(campaign)
    .bind(actor.id)
    .bind(role)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Err(Problem::conflict("Fai già parte di questa campagna."));
    }

    let view = campaign_view(&mut *tx, campaign, actor.id).await?;
    audit(
        &mut tx,
        actor.id,
        Some(campaign),
        "membership.joined",
        actor.id,
    )
    .await?;
    invalidate_for(&mut tx, campaign, actor.id).await?;
    changed(&mut tx, campaign, "membership.joined").await?;
    tx.commit().await?;
    Ok(Json(view))
}
