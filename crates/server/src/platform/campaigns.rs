mod invitations;
mod sessions;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, post},
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgExecutor, PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    Problem, Result,
    auth::{authenticate, authenticate_in},
    events::{audit, changed, invalidate_for},
};

pub use sessions::{require_live, require_live_in};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/campaigns", get(list).post(create))
        .route("/api/v1/campaigns/{campaign}", get(detail))
        .route("/api/v1/campaigns/{campaign}/members", get(members))
        .route(
            "/api/v1/campaigns/{campaign}/members/{account}",
            delete(revoke_member),
        )
        .route(
            "/api/v1/campaigns/{campaign}/invites",
            get(invitations::list).post(invitations::create),
        )
        .route(
            "/api/v1/campaigns/{campaign}/invites/{invite}",
            delete(invitations::revoke),
        )
        .route("/api/v1/campaign-invites/accept", post(invitations::accept))
        .route(
            "/api/v1/campaigns/{campaign}/sessions",
            post(sessions::start),
        )
        .route(
            "/api/v1/campaigns/{campaign}/sessions/{session}/end",
            post(sessions::end),
        )
}

#[derive(Clone, Copy, Deserialize, Serialize, sqlx::Type, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
enum CampaignRole {
    Dm,
    Player,
}

impl CampaignRole {
    fn as_str(self) -> &'static str {
        match self {
            Self::Dm => "dm",
            Self::Player => "player",
        }
    }

    fn require_dm(self) -> Result<()> {
        if self != Self::Dm {
            return Err(Problem::forbidden());
        }
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Capabilities {
    invite_players: bool,
    invite_dungeon_masters: bool,
    revoke_members: bool,
    manage_live_session: bool,
}

impl From<CampaignRole> for Capabilities {
    fn from(role: CampaignRole) -> Self {
        let dm = role == CampaignRole::Dm;
        Self {
            invite_players: dm,
            invite_dungeon_masters: dm,
            revoke_members: dm,
            manage_live_session: dm,
        }
    }
}

#[derive(FromRow)]
struct CampaignRow {
    id: Uuid,
    name: String,
    role: CampaignRole,
    is_owner: bool,
    live_id: Option<Uuid>,
    started_at: Option<OffsetDateTime>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Campaign {
    id: Uuid,
    name: String,
    role: CampaignRole,
    is_owner: bool,
    capabilities: Capabilities,
    live_session: Option<sessions::LiveSession>,
}

impl From<CampaignRow> for Campaign {
    fn from(row: CampaignRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            role: row.role,
            is_owner: row.is_owner,
            capabilities: row.role.into(),
            live_session: row
                .live_id
                .zip(row.started_at)
                .map(|(id, started_at)| sessions::LiveSession { id, started_at }),
        }
    }
}

#[derive(Serialize)]
struct Campaigns {
    campaigns: Vec<Campaign>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewCampaign {
    name: String,
}

const CAMPAIGN_VIEW: &str = "
    SELECT c.id, c.name, m.role, c.owner_id = m.account_id AS is_owner,
           s.id AS live_id, s.started_at
    FROM grimoria.memberships m
    JOIN grimoria.accounts a ON a.id = m.account_id
    JOIN grimoria.campaigns c ON c.id = m.campaign_id
    LEFT JOIN grimoria.game_sessions s ON s.campaign_id = c.id AND s.ended_at IS NULL
    WHERE m.account_id = $1 AND m.revoked_at IS NULL AND NOT a.suspended
      AND ($2::uuid IS NULL OR c.id = $2)
    ORDER BY lower(c.name), c.id";

async fn campaign_view(db: impl PgExecutor<'_>, campaign: Uuid, account: Uuid) -> Result<Campaign> {
    Ok(sqlx::query_as::<_, CampaignRow>(CAMPAIGN_VIEW)
        .bind(account)
        .bind(campaign)
        .fetch_one(db)
        .await?
        .into())
}

async fn list(State(db): State<PgPool>, headers: HeaderMap) -> Result<Json<Campaigns>> {
    let actor = authenticate(&db, &headers).await?;
    let campaigns = sqlx::query_as::<_, CampaignRow>(CAMPAIGN_VIEW)
        .bind(actor.id)
        .bind(None::<Uuid>)
        .fetch_all(&db)
        .await?
        .into_iter()
        .map(Campaign::from)
        .collect();
    Ok(Json(Campaigns { campaigns }))
}

async fn detail(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Campaign>> {
    let actor = authenticate(&db, &headers).await?;
    Ok(Json(campaign_view(&db, campaign, actor.id).await?))
}

async fn create(
    State(db): State<PgPool>,
    headers: HeaderMap,
    Json(input): Json<NewCampaign>,
) -> Result<(StatusCode, Json<Campaign>)> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    let name = input.name.trim();
    if !(1..=100).contains(&name.chars().count()) || name.contains('\0') {
        return Err(Problem::bad(
            "Il nome della campagna deve contenere da 1 a 100 caratteri.",
        ));
    }

    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO grimoria.campaigns (id, name, owner_id) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(name)
        .bind(actor.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO grimoria.memberships (campaign_id, account_id, role) VALUES ($1, $2, 'dm')",
    )
    .bind(id)
    .bind(actor.id)
    .execute(&mut *tx)
    .await?;
    let campaign = campaign_view(&mut *tx, id, actor.id).await?;
    audit(&mut tx, actor.id, Some(id), "campaign.created", id).await?;
    changed(&mut tx, id, "campaign.created").await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(campaign)))
}

/// Active membership for an already authenticated account.
pub async fn role(db: &PgPool, campaign: Uuid, account: Uuid) -> Result<String> {
    Ok(member_role(db, campaign, account)
        .await?
        .as_str()
        .to_owned())
}

async fn member_role(
    db: impl PgExecutor<'_>,
    campaign: Uuid,
    account: Uuid,
) -> Result<CampaignRole> {
    Ok(sqlx::query_scalar(
        "SELECT m.role FROM grimoria.memberships m
         JOIN grimoria.accounts a ON a.id = m.account_id
         WHERE m.campaign_id = $1 AND a.id = $2 AND m.revoked_at IS NULL AND NOT a.suspended",
    )
    .bind(campaign)
    .bind(account)
    .fetch_one(db)
    .await?)
}

/// Keeps membership and account authorization valid through transaction commit.
pub async fn role_in(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
) -> Result<String> {
    Ok(member_role_in(tx, campaign, account)
        .await?
        .as_str()
        .to_owned())
}

async fn member_role_in(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
) -> Result<CampaignRole> {
    // Keep the lock order shared with authenticated writes (account, then campaign).
    sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM grimoria.accounts WHERE id = $1 AND NOT suspended FOR SHARE",
    )
    .bind(account)
    .fetch_one(&mut **tx)
    .await?;
    lock_campaign(tx, campaign, false).await?;
    member_role(&mut **tx, campaign, account).await
}

async fn lock_campaign(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    write: bool,
) -> Result<Uuid> {
    let query = if write {
        "SELECT owner_id FROM grimoria.campaigns WHERE id = $1 FOR NO KEY UPDATE"
    } else {
        "SELECT owner_id FROM grimoria.campaigns WHERE id = $1 FOR SHARE"
    };
    Ok(sqlx::query_scalar(query)
        .bind(campaign)
        .fetch_one(&mut **tx)
        .await?)
}

pub(super) async fn authorize_dm_write(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
) -> Result<Uuid> {
    // Called after authenticate_in locks the account. Read membership after
    // locking the campaign so a concurrent revocation is visible.
    let owner_id = lock_campaign(tx, campaign, true).await?;
    member_role(&mut **tx, campaign, account)
        .await?
        .require_dm()?;
    Ok(owner_id)
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Member {
    account_id: Uuid,
    name: String,
    role: CampaignRole,
    is_owner: bool,
}

#[derive(Serialize)]
struct Members {
    members: Vec<Member>,
}

async fn members(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Members>> {
    let actor = authenticate(&db, &headers).await?;
    let mut tx = db.begin().await?;
    member_role_in(&mut tx, campaign, actor.id)
        .await?
        .require_dm()?;

    let members = sqlx::query_as(
        "SELECT m.account_id, a.name, m.role, c.owner_id = m.account_id AS is_owner
         FROM grimoria.memberships m
         JOIN grimoria.accounts a ON a.id = m.account_id
         JOIN grimoria.campaigns c ON c.id = m.campaign_id
         WHERE m.campaign_id = $1 AND m.revoked_at IS NULL
         ORDER BY is_owner DESC, lower(a.name), m.account_id",
    )
    .bind(campaign)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(Members { members }))
}

async fn revoke_member(
    State(db): State<PgPool>,
    Path((campaign, account)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<StatusCode> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    let owner = authorize_dm_write(&mut tx, campaign, actor.id).await?;
    if owner == account {
        return Err(Problem::conflict(
            "La membership del proprietario della campagna non può essere revocata.",
        ));
    }

    let updated = sqlx::query(
        "UPDATE grimoria.memberships SET revoked_at = clock_timestamp()
         WHERE campaign_id = $1 AND account_id = $2 AND revoked_at IS NULL",
    )
    .bind(campaign)
    .bind(account)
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
        "membership.revoked",
        account,
    )
    .await?;
    invalidate_for(&mut tx, campaign, account).await?;
    changed(&mut tx, campaign, "membership.revoked").await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
