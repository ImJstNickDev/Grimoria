use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{delete, get, patch},
};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    Problem, Result, audit, authenticate_in, lock_instance_accounts, new_token, token_hash,
};
use crate::platform::events::invalidate;

#[derive(Serialize, sqlx::FromRow)]
struct Account {
    id: Uuid,
    username: String,
    name: String,
    role: String,
    suspended: bool,
}

#[derive(Serialize)]
struct Accounts {
    accounts: Vec<Account>,
}

#[derive(Deserialize)]
struct Changes {
    role: Option<String>,
    suspended: Option<bool>,
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Invite {
    id: Uuid,
    max_uses: i32,
    remaining_uses: i32,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: OffsetDateTime,
    revoked: bool,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

#[derive(Serialize)]
struct Invites {
    invites: Vec<Invite>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewInvite {
    max_uses: i32,
    expires_in_hours: i32,
}

#[derive(Serialize)]
struct IssuedInvite {
    #[serde(flatten)]
    invite: Invite,
    token: String,
}

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/admin/accounts", get(accounts))
        .route("/api/v1/admin/accounts/{id}", patch(change_account))
        .route("/api/v1/admin/invites", get(invites).post(create_invite))
        .route("/api/v1/admin/invites/{id}", delete(revoke_invite))
}

async fn accounts(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Json<Accounts>> {
    let mut tx = pool.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    allow_admin(&actor.role)?;
    let accounts = sqlx::query_as(
        "SELECT id, username, name, role, suspended
         FROM grimoria.accounts ORDER BY username",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(Accounts { accounts }))
}

async fn change_account(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<Changes>,
) -> Result<Json<Account>> {
    let mut tx = pool.begin().await?;
    // Serialize account administration across processes so concurrent requests
    // cannot each remove a different active Owner.
    lock_instance_accounts(&mut tx).await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    allow_admin(&actor.role)?;
    if input.role.is_none() && input.suspended.is_none() {
        return Err(Problem::bad("Indica un ruolo o uno stato di accesso."));
    }

    let target: Account = sqlx::query_as(
        "SELECT id, username, name, role, suspended
         FROM grimoria.accounts WHERE id = $1 FOR NO KEY UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(Problem::missing)?;

    if actor.role == "admin" && (target.role != "member" || input.role.is_some()) {
        return Err(Problem::forbidden());
    }

    let role = input.role.as_deref().unwrap_or(&target.role);
    if !matches!(role, "owner" | "admin" | "member") {
        return Err(Problem::bad("Ruolo di istanza sconosciuto."));
    }
    let suspended = input.suspended.unwrap_or(target.suspended);
    if target.role == "owner" && !target.suspended && (role != "owner" || suspended) {
        let has_another_owner: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM grimoria.accounts
             WHERE id <> $1 AND role = 'owner' AND NOT suspended)",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if !has_another_owner {
            return Err(Problem::conflict(
                "L’ultimo Owner attivo deve mantenere l’accesso.",
            ));
        }
    }

    let changed_role = role != target.role;
    let changed_access = suspended != target.suspended;
    if !changed_role && !changed_access {
        tx.commit().await?;
        return Ok(Json(target));
    }
    let account = sqlx::query_as(
        "UPDATE grimoria.accounts SET role = $2, suspended = $3 WHERE id = $1
         RETURNING id, username, name, role, suspended",
    )
    .bind(id)
    .bind(role)
    .bind(suspended)
    .fetch_one(&mut *tx)
    .await?;
    if suspended {
        sqlx::query("DELETE FROM grimoria.sessions WHERE account_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if changed_role {
        audit(&mut tx, actor.id, None, "account.role_changed", id).await?;
    }
    if changed_access {
        let action = if suspended {
            "account.suspended"
        } else {
            "account.restored"
        };
        audit(&mut tx, actor.id, None, action, id).await?;
        invalidate_account_campaigns(&mut tx, id).await?;
    }
    tx.commit().await?;
    Ok(Json(account))
}

async fn invalidate_account_campaigns(
    tx: &mut Transaction<'_, Postgres>,
    account: Uuid,
) -> Result<()> {
    let campaigns = sqlx::query_scalar::<_, Uuid>(
        "SELECT campaign_id FROM grimoria.memberships
         WHERE account_id = $1 AND revoked_at IS NULL ORDER BY campaign_id",
    )
    .bind(account)
    .fetch_all(&mut **tx)
    .await?;
    for campaign in campaigns {
        invalidate(tx, campaign).await?;
    }
    Ok(())
}

async fn invites(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Json<Invites>> {
    let mut tx = pool.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    allow_owner(&actor.role)?;
    let invites = sqlx::query_as(
        "SELECT id, max_uses, remaining_uses, expires_at, revoked, created_at
         FROM grimoria.instance_invites ORDER BY created_at DESC, id",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(Invites { invites }))
}

async fn create_invite(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Json(input): Json<NewInvite>,
) -> Result<(StatusCode, Json<IssuedInvite>)> {
    let mut tx = pool.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    allow_owner(&actor.role)?;
    if !(1..=1_000).contains(&input.max_uses) || !(1..=720).contains(&input.expires_in_hours) {
        return Err(Problem::bad(
            "L’invito deve consentire da 1 a 1000 utilizzi e scadere dopo 1–720 ore.",
        ));
    }
    let id = Uuid::new_v4();
    let token = new_token();
    let invite = sqlx::query_as(
        "INSERT INTO grimoria.instance_invites (id, token_hash, max_uses, remaining_uses, expires_at)
         VALUES ($1, $2, $3, $3, statement_timestamp() + $4 * interval '1 hour')
         RETURNING id, max_uses, remaining_uses, expires_at, revoked, created_at",
    )
    .bind(id)
    .bind(token_hash(&token))
    .bind(input.max_uses)
    .bind(input.expires_in_hours)
    .fetch_one(&mut *tx)
    .await?;
    audit(&mut tx, actor.id, None, "instance.invite_created", id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(IssuedInvite { invite, token })))
}

async fn revoke_invite(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode> {
    let mut tx = pool.begin().await?;
    let actor = authenticate_in(&mut tx, &headers).await?;
    allow_owner(&actor.role)?;
    let changed = sqlx::query(
        "UPDATE grimoria.instance_invites SET revoked = true WHERE id = $1 AND NOT revoked",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if changed.rows_affected() != 0 {
        audit(&mut tx, actor.id, None, "instance.invite_revoked", id).await?;
    } else {
        sqlx::query_scalar::<_, bool>(
            "SELECT revoked FROM grimoria.instance_invites WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(Problem::missing)?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

fn allow_admin(role: &str) -> Result<()> {
    matches!(role, "owner" | "admin")
        .then_some(())
        .ok_or_else(Problem::forbidden)
}

fn allow_owner(role: &str) -> Result<()> {
    (role == "owner")
        .then_some(())
        .ok_or_else(Problem::forbidden)
}
