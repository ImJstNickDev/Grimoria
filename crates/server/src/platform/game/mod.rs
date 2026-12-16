use axum::{
    Router,
    http::{HeaderMap, StatusCode},
    routing::get,
};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Problem, Result, auth, campaigns, events};

pub(in crate::platform) mod concentration;
pub(in crate::platform) mod effects;
mod history;
pub(in crate::platform) mod hp;
pub(in crate::platform) mod inventory;
mod policy;
mod receipt;
mod runtime;
pub(in crate::platform) use runtime::d20_substitution;
pub(in crate::platform) use runtime::spell_recognition;
pub(in crate::platform) mod transformation;
pub(in crate::platform) use runtime::{CastResultLink, HealthDecision, HealthRecipient};
pub(in crate::platform) use runtime::{ItemTurn, sentient_suspend, sentient_turn};
pub(in crate::platform) use runtime::{
    BonusActionCapability, BonusActionOption, acquired_sheet_feature, action_surge_used,
    active_rest_proficiencies, apply_training_grants, combat_action_sources, effective_training,
    equipment, grant_narrative_inspiration, save_action_surge, tool_training_rank,
};

pub(crate) use history::{
    Disclosure, DisclosureAudience, GameEvent, record_event, record_event_as,
};
pub(crate) use receipt::{CommandMeta, complete, reserve};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/campaigns/{campaign}/history", get(history::list))
        .merge(hp::routes())
        .merge(inventory::routes())
        .merge(effects::routes())
        .merge(policy::routes())
        .merge(runtime::routes())
}

type Tx<'a> = Transaction<'a, Postgres>;

pub(crate) struct GameActor {
    pub account_id: Uuid,
    pub is_dm: bool,
    pub joined_at: OffsetDateTime,
    pub membership_epoch: Uuid,
}

/// Acquire authorization in the same order as Platform Core writes.
/// Domain code takes any module and entity locks after this campaign lease.
pub(crate) async fn begin<'a>(
    pool: &'a PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
) -> Result<(Tx<'a>, GameActor)> {
    let mut tx = pool.begin().await?;
    let account = auth::authenticate_in(&mut tx, headers).await?.id;
    let is_dm = campaigns::role_in(&mut tx, campaign, account).await? == "dm";
    let actor = enroll(&mut tx, campaign, account, is_dm).await?;
    Ok((tx, actor))
}

pub(in crate::platform) async fn begin_mechanics<'a>(
    pool: &'a PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
) -> Result<(Tx<'a>, GameActor)> {
    let (mut tx, actor) = begin(pool, headers, campaign).await?;
    super::catalog::provenance::ensure_safe(&mut tx, campaign).await?;
    Ok((tx, actor))
}

/// A campaign-wide settings write must take the exclusive lease up front.
pub(crate) async fn begin_dm_write<'a>(
    pool: &'a PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
) -> Result<(Tx<'a>, GameActor)> {
    let mut tx = pool.begin().await?;
    let account = auth::authenticate_in(&mut tx, headers).await?.id;
    campaigns::authorize_dm_write(&mut tx, campaign, account).await?;
    let actor = enroll(&mut tx, campaign, account, true).await?;
    Ok((tx, actor))
}

pub(crate) async fn enroll(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account_id: Uuid,
    is_dm: bool,
) -> Result<GameActor> {
    let joined_at = sqlx::query_scalar(
        "SELECT joined_at FROM grimoria.memberships
         WHERE campaign_id = $1 AND account_id = $2 AND revoked_at IS NULL",
    )
    .bind(campaign)
    .bind(account_id)
    .fetch_one(&mut **tx)
    .await?;
    Ok(GameActor {
        account_id,
        is_dm,
        joined_at,
        membership_epoch: membership_epoch(campaign, account_id, joined_at),
    })
}

pub(in crate::platform) fn membership_epoch(
    campaign: Uuid,
    account: Uuid,
    joined_at: OffsetDateTime,
) -> Uuid {
    let mut hash = Sha256::new();
    hash.update(b"grimoria.game.membership-epoch.v1\0");
    hash.update(campaign.as_bytes());
    hash.update(account.as_bytes());
    hash.update(joined_at.unix_timestamp_nanos().to_be_bytes());
    let mut epoch = [0; 16];
    epoch.copy_from_slice(&hash.finalize()[..16]);
    Uuid::from_bytes(epoch)
}

/// Compare the enrollment used to prepare a new command after reauthorizing
/// the actor. An earlier enrollment cannot apply a command after rejoining.
pub(crate) fn require_enrollment(actor: &GameActor, expected: Uuid) -> Result<()> {
    if actor.membership_epoch != expected {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "membership_changed",
            "L’iscrizione alla campagna è cambiata. Aggiorna la scheda prima di riprovare.",
        ));
    }
    Ok(())
}

pub(crate) async fn live_session(tx: &mut Tx<'_>, campaign: Uuid) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM grimoria.game_sessions WHERE campaign_id = $1 AND ended_at IS NULL",
    )
    .bind(campaign)
    .fetch_optional(&mut **tx)
    .await?)
}

/// An explicitly absent expected session is stale if a session has since opened.
pub(crate) async fn require_session(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    expected: Option<Uuid>,
) -> Result<Option<Uuid>> {
    let current = live_session(tx, campaign).await?;
    if current != expected {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "session_changed",
            "La sessione è cambiata. Aggiorna la scheda prima di riprovare.",
        ));
    }
    Ok(current)
}

/// Publish an opaque invalidation to current members who can see this sheet.
pub(crate) async fn changed_for_character(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    owner_account_id: Uuid,
    kind: &str,
) -> Result<()> {
    let recipients = sqlx::query_scalar(
        "SELECT m.account_id FROM grimoria.memberships m
         JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
         WHERE m.campaign_id = $1 AND m.revoked_at IS NULL
           AND (m.role = 'dm' OR m.account_id = $2)
         ORDER BY m.account_id",
    )
    .bind(campaign)
    .bind(owner_account_id)
    .fetch_all(&mut **tx)
    .await?;
    for recipient in recipients {
        events::changed_for(tx, campaign, recipient, kind).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    #[test]
    fn membership_epochs_are_stable_and_bound_to_each_enrollment() {
        let campaign = Uuid::new_v4();
        let account_id = Uuid::new_v4();
        let joined_at = OffsetDateTime::UNIX_EPOCH + Duration::seconds(1);
        let epoch = membership_epoch(campaign, account_id, joined_at);
        assert_eq!(epoch, membership_epoch(campaign, account_id, joined_at));
        assert_ne!(
            epoch,
            membership_epoch(Uuid::new_v4(), account_id, joined_at)
        );
        assert_ne!(epoch, membership_epoch(campaign, Uuid::new_v4(), joined_at));
        let newer = joined_at + Duration::microseconds(1);
        assert_ne!(epoch, membership_epoch(campaign, account_id, newer));
        let actor = GameActor {
            account_id,
            is_dm: false,
            joined_at: newer,
            membership_epoch: membership_epoch(campaign, account_id, newer),
        };
        assert_eq!(
            require_enrollment(&actor, epoch).unwrap_err().code,
            "membership_changed"
        );
        assert!(require_enrollment(&actor, actor.membership_epoch).is_ok());
    }
}
