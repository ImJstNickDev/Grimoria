use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use grimoria_compendium::builder::CharacterProfile;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction, types::Json as DbJson};
use uuid::Uuid;

use super::{
    CommandMeta, GameActor, GameEvent, begin, begin_dm_write, changed_for_character, complete,
    live_session, record_event, require_enrollment, require_session, reserve,
};
use crate::platform::{
    Problem, Result,
    builder::profile::{self, SheetProfile},
    events,
    options::require_module_tx,
};

type Tx<'a> = Transaction<'a, Postgres>;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/game/policy",
            get(get_campaign_policy).put(put_campaign_policy),
        )
        .route(
            "/api/v1/campaigns/{campaign}/game/characters/{character}/policy",
            get(get_character_policy).put(put_character_policy),
        )
        .route(
            "/api/v1/campaigns/{campaign}/game/characters/{character}/profile",
            get(get_profile).put(put_profile),
        )
}

// Register an action only once it has an authoritative command.
#[derive(Clone, Copy)]
pub(super) enum Action {
    /// Reserved corrections managed by Il Dungeon Master.
    CurrentHp,
    HitPoints(HitPointAction),
    Runtime(RuntimeAction),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum RuntimeAction {
    SpendResource,
    RecoverResource,
    CorrectResource,
    Convert,
    GrantInspiration,
    SpendInspiration,
    AssignInspiration,
    SetFavorite,
    ActivateAbility,
    EndAbility,
}

impl RuntimeAction {
    const ALL: [Self; 10] = [
        Self::SpendResource,
        Self::RecoverResource,
        Self::CorrectResource,
        Self::Convert,
        Self::GrantInspiration,
        Self::SpendInspiration,
        Self::AssignInspiration,
        Self::SetFavorite,
        Self::ActivateAbility,
        Self::EndAbility,
    ];

    fn requires_dm(self) -> bool {
        matches!(self, Self::CorrectResource | Self::GrantInspiration)
    }
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum InventoryAction {
    Wallet,
    TransferCoins,
    Offer,
    Drop,
    Pickup,
    Equip,
    Attune,
    Use,
}

impl InventoryAction {
    const ALL: [Self; 8] = [
        Self::Wallet,
        Self::TransferCoins,
        Self::Offer,
        Self::Drop,
        Self::Pickup,
        Self::Equip,
        Self::Attune,
        Self::Use,
    ];
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum HitPointAction {
    SetCurrent,
    Heal,
    Damage,
    DeathSave,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum ProfileField {
    Gender,
    Alignment,
    Age,
    Height,
    Weight,
    Eyes,
    Skin,
    Hair,
    Appearance,
    Backstory,
    PersonalityTraits,
    Ideals,
    Bonds,
    Flaws,
}

impl ProfileField {
    const ALL: [Self; 14] = [
        Self::Gender,
        Self::Alignment,
        Self::Age,
        Self::Height,
        Self::Weight,
        Self::Eyes,
        Self::Skin,
        Self::Hair,
        Self::Appearance,
        Self::Backstory,
        Self::PersonalityTraits,
        Self::Ideals,
        Self::Bonds,
        Self::Flaws,
    ];
}

type ProfilePermissions = BTreeMap<ProfileField, bool>;

#[derive(Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Details {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    hit_points: BTreeMap<HitPointAction, bool>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    runtime: BTreeMap<RuntimeAction, bool>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    inventory: BTreeMap<InventoryAction, bool>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    profile_fields: ProfilePermissions,
}

impl Details {
    fn is_empty(&self) -> bool {
        self.hit_points.is_empty()
            && self.runtime.is_empty()
            && self.inventory.is_empty()
            && self.profile_fields.is_empty()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Actions {
    pub current_hp: bool,
    pub profile: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Overrides {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    current_hp: Option<bool>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    profile: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CampaignPolicy {
    revision: i32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    legacy_asi_feats: bool,
    outside_session: bool,
    actions: Actions,
    #[serde(skip_serializing_if = "Details::is_empty")]
    details: Details,
}

impl Default for CampaignPolicy {
    fn default() -> Self {
        Self {
            revision: 0,
            legacy_asi_feats: false,
            outside_session: false,
            actions: Actions {
                current_hp: true,
                profile: true,
            },
            details: Details::default(),
        }
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct CharacterPolicy {
    revision: i32,
    actions: Overrides,
    #[serde(skip_serializing_if = "Details::is_empty")]
    details: Details,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CampaignInput {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_revision: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    legacy_asi_feats: Option<bool>,
    outside_session: bool,
    actions: Actions,
    details: Option<Details>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CharacterInput {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_revision: i32,
    actions: Overrides,
    details: Option<Details>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProfileInput {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_revision: i32,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    profile: Option<CharacterProfile>,
}

pub(super) struct CharacterAccess {
    pub id: Uuid,
    pub account_id: Uuid,
    pub active: bool,
    pub alive: bool,
}

impl CharacterAccess {
    fn from_profile(id: Uuid, profile: &SheetProfile) -> Self {
        Self {
            id,
            account_id: profile.account_id,
            active: profile.active,
            alive: profile.alive,
        }
    }

    pub(super) fn playable(&self) -> bool {
        self.active && self.alive
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum BlockedReason {
    OutsideSession,
    Permission,
    Unavailable,
}

pub(super) struct Effective {
    pub session_id: Option<Uuid>,
    pub hit_points: HitPointPermissions,
    pub runtime: BTreeMap<RuntimeAction, bool>,
    pub inventory: BTreeMap<InventoryAction, bool>,
    profile_fields: ProfilePermissions,
    profile_blocked: Option<BlockedReason>,
}

#[derive(Clone, Copy)]
pub(super) struct HitPointPermissions {
    pub set_current: bool,
    pub heal: bool,
    pub damage: bool,
    pub death_save: bool,
}

impl HitPointPermissions {
    fn permits(self, action: HitPointAction) -> bool {
        match action {
            HitPointAction::SetCurrent => self.set_current,
            HitPointAction::Heal => self.heal,
            HitPointAction::Damage => self.damage,
            HitPointAction::DeathSave => self.death_save,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProfileView {
    membership_epoch: Uuid,
    revision: i32,
    profile: Option<CharacterProfile>,
    can_edit: bool,
    expected_session_id: Option<Uuid>,
    blocked_reason: Option<BlockedReason>,
    profile_fields: ProfilePermissions,
}

pub(super) async fn effective(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    target: &CharacterAccess,
) -> Result<Effective> {
    let session_id = live_session(tx, campaign).await?;
    effective_in_session(tx, campaign, actor, target, session_id).await
}

pub(super) async fn authorize(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    target: &CharacterAccess,
    action: Action,
    expected_session_id: Option<Uuid>,
) -> Result<Option<Uuid>> {
    let session_id = require_session(tx, campaign, expected_session_id).await?;
    let permissions = effective_in_session(tx, campaign, actor, target, session_id).await?;
    let allowed = match action {
        Action::CurrentHp => actor.is_dm && permissions.hit_points.set_current,
        Action::HitPoints(action) => permissions.hit_points.permits(action),
        Action::Runtime(action) => permissions.runtime[&action],
    };
    if allowed {
        Ok(session_id)
    } else {
        Err(Problem::forbidden())
    }
}

async fn effective_in_session(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    target: &CharacterAccess,
    session_id: Option<Uuid>,
) -> Result<Effective> {
    let playable = target.playable();
    if actor.is_dm {
        return Ok(Effective {
            session_id,
            runtime: RuntimeAction::ALL
                .into_iter()
                .map(|action| {
                    (
                        action,
                        playable
                            && (action != RuntimeAction::SetFavorite
                                || actor.account_id == target.account_id),
                    )
                })
                .collect(),
            inventory: InventoryAction::ALL
                .into_iter()
                .map(|action| (action, playable))
                .collect(),
            hit_points: HitPointPermissions {
                set_current: playable,
                heal: playable,
                damage: playable,
                death_save: playable,
            },
            profile_fields: ProfileField::ALL
                .into_iter()
                .map(|field| (field, true))
                .collect(),
            profile_blocked: None,
        });
    }
    if actor.account_id != target.account_id {
        return Err(Problem::missing());
    }
    let defaults = campaign_policy(tx, campaign).await?;
    let overrides = character_policy(tx, campaign, target.id).await?;
    let current_hp = overrides
        .actions
        .current_hp
        .unwrap_or(defaults.actions.current_hp);
    let profile = overrides
        .actions
        .profile
        .unwrap_or(defaults.actions.profile);
    let outside = session_id.is_none() && !defaults.outside_session;
    let hit_points = |action| {
        playable
            && current_hp
            && !outside
            && inherits(
                &defaults.details.hit_points,
                &overrides.details.hit_points,
                action,
            )
    };
    let mut profile_fields: ProfilePermissions = ProfileField::ALL
        .into_iter()
        .map(|field| {
            (
                field,
                profile
                    && inherits(
                        &defaults.details.profile_fields,
                        &overrides.details.profile_fields,
                        field,
                    ),
            )
        })
        .collect();
    let profile_blocked = if !playable {
        Some(BlockedReason::Unavailable)
    } else if !profile_fields.values().any(|allowed| *allowed) {
        Some(BlockedReason::Permission)
    } else if outside {
        Some(BlockedReason::OutsideSession)
    } else {
        None
    };
    if profile_blocked.is_some() {
        for allowed in profile_fields.values_mut() {
            *allowed = false;
        }
    }
    Ok(Effective {
        session_id,
        runtime: RuntimeAction::ALL
            .into_iter()
            .map(|action| {
                let allowed = playable
                    && !action.requires_dm()
                    && !outside
                    && inherits(
                        &defaults.details.runtime,
                        &overrides.details.runtime,
                        action,
                    );
                (action, allowed)
            })
            .collect(),
        inventory: InventoryAction::ALL
            .into_iter()
            .map(|action| {
                (
                    action,
                    playable
                        && !outside
                        && inherits(
                            &defaults.details.inventory,
                            &overrides.details.inventory,
                            action,
                        ),
                )
            })
            .collect(),
        hit_points: HitPointPermissions {
            set_current: hit_points(HitPointAction::SetCurrent),
            heal: hit_points(HitPointAction::Heal),
            damage: hit_points(HitPointAction::Damage),
            death_save: hit_points(HitPointAction::DeathSave),
        },
        profile_fields,
        profile_blocked,
    })
}

fn inherits<T: Ord>(defaults: &BTreeMap<T, bool>, overrides: &BTreeMap<T, bool>, key: T) -> bool {
    overrides
        .get(&key)
        .or_else(|| defaults.get(&key))
        .copied()
        .unwrap_or(true)
}

async fn campaign_policy(tx: &mut Tx<'_>, campaign: Uuid) -> Result<CampaignPolicy> {
    #[derive(sqlx::FromRow)]
    struct PolicyRow {
        revision: i32,
        outside_session: bool,
        legacy_asi_feats: bool,
        current_hp: bool,
        profile: bool,
        details: DbJson<Details>,
    }

    let configured = sqlx::query_as::<_, PolicyRow>(
        "SELECT revision, outside_session, legacy_asi_feats, current_hp, profile, details
         FROM grimoria.game_campaign_policies WHERE campaign_id = $1",
    )
    .bind(campaign)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(configured
        .map(|row| CampaignPolicy {
            revision: row.revision,
            outside_session: row.outside_session,
            legacy_asi_feats: row.legacy_asi_feats,
            actions: Actions {
                current_hp: row.current_hp,
                profile: row.profile,
            },
            details: row.details.0,
        })
        .unwrap_or_default())
}

async fn character_policy(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
) -> Result<CharacterPolicy> {
    let configured: Option<(i32, Option<bool>, Option<bool>, DbJson<Details>)> = sqlx::query_as(
        "SELECT revision, current_hp, profile, details
         FROM grimoria.game_character_policies WHERE campaign_id = $1 AND character_id = $2",
    )
    .bind(campaign)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(configured
        .map(
            |(revision, current_hp, profile, DbJson(details))| CharacterPolicy {
                revision,
                actions: Overrides {
                    current_hp,
                    profile,
                },
                details,
            },
        )
        .unwrap_or_default())
}

async fn character_owner(tx: &mut Tx<'_>, campaign: Uuid, character: Uuid) -> Result<Uuid> {
    Ok(sqlx::query_scalar(
        "SELECT account_id FROM grimoria.character_sheets
         WHERE campaign_id = $1 AND character_id = $2",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?)
}

fn require_dm(actor: &GameActor) -> Result<()> {
    if actor.is_dm {
        Ok(())
    } else {
        Err(Problem::forbidden())
    }
}

fn require_revision(revision: i32, expected: i32) -> Result<()> {
    if revision == expected {
        Ok(())
    } else {
        Err(Problem::new(
            StatusCode::CONFLICT,
            "stale_revision",
            "Le informazioni sono cambiate. Rileggile prima di salvare.",
        ))
    }
}

fn with_epoch(mut view: Value, actor: &GameActor) -> Value {
    view["membershipEpoch"] = json!(actor.membership_epoch);
    view
}

async fn get_campaign_policy(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    require_dm(&actor)?;
    let policy = campaign_policy(&mut tx, campaign).await?;
    tx.commit().await?;
    Ok(Json(with_epoch(json!(policy), &actor)))
}

async fn put_campaign_policy(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    input: std::result::Result<Json<CampaignInput>, JsonRejection>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin_dm_write(&db, &headers, campaign).await?;
    let Json(input) = input.map_err(|_| Problem::bad("Impostazioni di gioco non valide."))?;
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let kind = "game.policy_changed";
    if let Some(replay) = reserve(&mut tx, campaign, &actor, &meta, kind, &input).await? {
        tx.commit().await?;
        return Ok(Json(replay));
    }
    let before = campaign_policy(&mut tx, campaign).await?;
    require_revision(before.revision, input.expected_revision)?;
    let details = input.details.as_ref().unwrap_or(&before.details);
    let legacy_asi_feats = input.legacy_asi_feats.unwrap_or(before.legacy_asi_feats);
    let changed = before.legacy_asi_feats != legacy_asi_feats
        || before.outside_session != input.outside_session
        || before.actions != input.actions
        || &before.details != details;
    let current = if changed {
        let revision = sqlx::query_scalar(
            "INSERT INTO grimoria.game_campaign_policies
                 AS policy (campaign_id, revision, outside_session, current_hp, profile, details, legacy_asi_feats)
             VALUES ($1,1,$2,$3,$4,$5,$6)
             ON CONFLICT(campaign_id) DO UPDATE SET revision = policy.revision + 1,
                 outside_session = EXCLUDED.outside_session,
                 legacy_asi_feats = EXCLUDED.legacy_asi_feats,
                 current_hp = EXCLUDED.current_hp, profile = EXCLUDED.profile,
                 details = EXCLUDED.details
             RETURNING revision",
        )
        .bind(campaign)
        .bind(input.outside_session)
        .bind(input.actions.current_hp)
        .bind(input.actions.profile)
        .bind(DbJson(details))
        .bind(legacy_asi_feats)
        .fetch_one(&mut *tx)
        .await?;
        let after = CampaignPolicy {
            revision,
            legacy_asi_feats,
            outside_session: input.outside_session,
            actions: input.actions,
            details: details.clone(),
        };
        let session_id = live_session(&mut tx, campaign).await?;
        record_event(
            &mut tx,
            campaign,
            &actor,
            GameEvent {
                kind,
                session_id,
                character_id: None,
                command_id: Some(meta.command_id),
                before: json!(before),
                after: json!(after),
                disclosure: None,
            },
        )
        .await?;
        after
    } else {
        before
    };
    let outcome = with_epoch(json!(current), &actor);
    complete(&mut tx, campaign, &actor, &meta, &outcome).await?;
    if changed {
        events::changed(&mut tx, campaign, kind).await?;
    }
    tx.commit().await?;
    Ok(Json(outcome))
}

async fn get_character_policy(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    require_dm(&actor)?;
    character_owner(&mut tx, campaign, character).await?;
    let policy = character_policy(&mut tx, campaign, character).await?;
    tx.commit().await?;
    Ok(Json(with_epoch(json!(policy), &actor)))
}

async fn put_character_policy(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<CharacterInput>, JsonRejection>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin_dm_write(&db, &headers, campaign).await?;
    let owner = character_owner(&mut tx, campaign, character).await?;
    let Json(input) = input.map_err(|_| Problem::bad("Permessi del personaggio non validi."))?;
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let kind = "character.permissions_changed";
    if let Some(replay) =
        reserve(&mut tx, campaign, &actor, &meta, kind, &(character, &input)).await?
    {
        tx.commit().await?;
        return Ok(Json(replay));
    }
    let before = character_policy(&mut tx, campaign, character).await?;
    require_revision(before.revision, input.expected_revision)?;
    let details = input.details.as_ref().unwrap_or(&before.details);
    let changed = before.actions != input.actions || &before.details != details;
    let current = if changed {
        let revision = sqlx::query_scalar(
            "INSERT INTO grimoria.game_character_policies
                 AS policy (campaign_id, character_id, revision, current_hp, profile, details)
             VALUES ($1,$2,1,$3,$4,$5)
             ON CONFLICT(campaign_id, character_id) DO UPDATE SET revision = policy.revision + 1,
                 current_hp = EXCLUDED.current_hp, profile = EXCLUDED.profile,
                 details = EXCLUDED.details
             RETURNING revision",
        )
        .bind(campaign)
        .bind(character)
        .bind(input.actions.current_hp)
        .bind(input.actions.profile)
        .bind(DbJson(details))
        .fetch_one(&mut *tx)
        .await?;
        let after = CharacterPolicy {
            revision,
            actions: input.actions,
            details: details.clone(),
        };
        let session_id = live_session(&mut tx, campaign).await?;
        record_event(
            &mut tx,
            campaign,
            &actor,
            GameEvent {
                kind,
                session_id,
                character_id: Some(character),
                command_id: Some(meta.command_id),
                before: json!(before),
                after: json!(after),
                disclosure: None,
            },
        )
        .await?;
        after
    } else {
        before
    };
    let outcome = with_epoch(json!(current), &actor);
    complete(&mut tx, campaign, &actor, &meta, &outcome).await?;
    if changed {
        changed_for_character(&mut tx, campaign, owner, kind).await?;
    }
    tx.commit().await?;
    Ok(Json(outcome))
}

async fn get_profile(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<ProfileView>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    let sheet = profile::sheet_profile(
        &mut tx,
        campaign,
        character,
        actor.account_id,
        actor.is_dm,
        false,
    )
    .await?;
    let target = CharacterAccess::from_profile(character, &sheet);
    let permissions = effective(&mut tx, campaign, &actor, &target).await?;
    let view = ProfileView {
        membership_epoch: actor.membership_epoch,
        revision: sheet.revision,
        profile: sheet.profile,
        can_edit: permissions.profile_blocked.is_none(),
        expected_session_id: permissions.session_id,
        blocked_reason: permissions.profile_blocked,
        profile_fields: permissions.profile_fields,
    };
    tx.commit().await?;
    Ok(Json(view))
}

async fn put_profile(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<ProfileInput>, JsonRejection>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    let sheet = profile::sheet_profile(
        &mut tx,
        campaign,
        character,
        actor.account_id,
        actor.is_dm,
        true,
    )
    .await?;
    let Json(mut input) = input.map_err(|_| Problem::bad("Profilo del personaggio non valido."))?;
    let target = CharacterAccess::from_profile(character, &sheet);
    let session_id = require_session(&mut tx, campaign, input.expected_session_id).await?;
    let permissions = effective_in_session(&mut tx, campaign, &actor, &target, session_id).await?;
    if permissions.profile_blocked.is_some() {
        return Err(Problem::forbidden());
    }
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let kind = "character.profile_changed";
    if let Some(replay) =
        reserve(&mut tx, campaign, &actor, &meta, kind, &(character, &input)).await?
    {
        tx.commit().await?;
        return Ok(Json(replay));
    }
    require_revision(sheet.revision, input.expected_revision)?;
    profile::normalize_profile(&mut input.profile)?;
    let fields = changed_profile_fields(sheet.profile.as_ref(), input.profile.as_ref())?;
    if fields
        .iter()
        .any(|field| permissions.profile_fields.get(field) != Some(&true))
    {
        return Err(Problem::forbidden());
    }
    let changed = sheet.profile != input.profile;
    let revision = if changed {
        let revision = profile::save_sheet_profile(
            &mut tx,
            campaign,
            character,
            actor.account_id,
            input.profile.as_ref(),
        )
        .await?;
        record_event(
            &mut tx,
            campaign,
            &actor,
            GameEvent {
                kind,
                session_id,
                character_id: Some(character),
                command_id: Some(meta.command_id),
                before: json!({"revision":sheet.revision}),
                after: json!({"revision":revision,"fields":fields}),
                disclosure: None,
            },
        )
        .await?;
        revision
    } else {
        sheet.revision
    };
    let outcome = with_epoch(json!({"revision":revision,"profile":input.profile}), &actor);
    complete(&mut tx, campaign, &actor, &meta, &outcome).await?;
    if changed {
        changed_for_character(
            &mut tx,
            campaign,
            target.account_id,
            "character.sheet_changed",
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(outcome))
}

fn changed_profile_fields(
    before: Option<&CharacterProfile>,
    after: Option<&CharacterProfile>,
) -> Result<Vec<ProfileField>> {
    let before = json!(before);
    let after = json!(after);
    [before.as_object(), after.as_object()]
        .into_iter()
        .flatten()
        .flat_map(|profile| profile.keys())
        .filter(|field| before.get(*field) != after.get(*field))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|field| {
            serde_json::from_value(Value::String(field.clone())).map_err(|_| Problem::internal())
        })
        .collect()
}
