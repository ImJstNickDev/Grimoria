use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use grimoria_compendium::builder::EntryRef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool, types::Json as DbJson};
use uuid::Uuid;

use super::{
    CommandMeta, GameActor, GameEvent, Tx, begin, begin_mechanics, changed_for_character, complete,
    policy::{self, CharacterAccess, RuntimeAction},
    record_event, require_enrollment, reserve,
};
use crate::platform::{
    Problem, Result,
    builder::storage::{SheetReference, sheet_references},
    combat::{AbilityCombat, AbilityTurn, OwnTurn},
    options::require_module_tx,
    people::PersonView,
    runtime_timing,
};

pub(in crate::platform::game) mod activation;
mod combat;
pub(in crate::platform) mod d20_substitution;
mod form_ability;
mod magic;
pub(in crate::platform) use combat::{
    BonusActionCapability, BonusActionOption, action_surge_used, combat_action_sources,
    save_action_surge,
};
pub(in crate::platform::game) use magic::interrupt_casting_for_focus;
pub(in crate::platform) use magic::recognition as spell_recognition;
pub(in crate::platform::game) use magic::sentient::prevents_voluntary_detuning;
pub(in crate::platform) use magic::sentient::{ItemTurn, sentient_suspend, sentient_turn};
pub(in crate::platform) use magic::{CastResultLink, HealthDecision, HealthRecipient};
mod offense;
mod resource_conversions;
mod resource_recovery;
mod resources;
pub(in crate::platform) use resources::acquired as acquired_sheet_feature;
mod rest;
mod rest_rules;
use offense::Favorite;
use resources::{
    BalanceChange, Conversion, ConversionId, ConversionTurn, Pool, active_capability,
    same_reference,
};
pub(super) use rest::{RestHistoryVisibility, rest_history_visibility};
pub(in crate::platform) use rest_rules::rest_choice::proficiency::{
    active_rest_proficiencies, apply_training_grants, effective_training,
};
pub(in crate::platform) use rest_rules::rest_choice::tool_training_rank;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/runtime",
            get(view).post(command),
        )
        .merge(rest::routes())
        .merge(magic::routes())
        .merge(form_ability::routes())
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum InspirationOrigin {
    DungeonMaster,
    Resourceful,
    Assignment,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InspirationGrant {
    origin: InspirationOrigin,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<EntryRef>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PrivateState {
    inspiration: Option<InspirationGrant>,
    excess_inspiration: Option<InspirationGrant>,
    wild_shape_to_slot_used: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    slot_to_wild_shape_visit: Option<(Uuid, i32)>,
    #[serde(skip_serializing_if = "resource_conversions::Uses::is_empty")]
    resource_conversion_uses: resource_conversions::Uses,
    sorcerous_restoration_used: bool,
    slot_recovery_uses: rest_rules::slot_recovery::Uses,
    resource_recovery_used: BTreeSet<EntryRef>,
    portent: Vec<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    d20_substitution: Vec<d20_substitution::Pool>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    d20_substitution_turns: BTreeMap<String, d20_substitution::Turn>,
    favorites: BTreeSet<String>,
    action_surge_used: u32,
    target_cast_uses: BTreeMap<String, BTreeSet<Uuid>>,
}

impl PrivateState {
    fn grant(&mut self, grant: InspirationGrant) -> Result<()> {
        if self.inspiration.is_none() {
            self.inspiration = Some(grant);
        } else if self.excess_inspiration.is_none() {
            self.excess_inspiration = Some(grant);
        } else {
            return Err(Problem::conflict(
                "Assegna o scarta prima l’ispirazione in eccedenza.",
            ));
        }
        Ok(())
    }

    fn inspiration_history(&self) -> Value {
        json!({
            "available":self.inspiration.is_some(),
            "excess":self.excess_inspiration.is_some(),
            "origin":self.inspiration.as_ref().map(|grant| grant.origin),
            "excessOrigin":self.excess_inspiration.as_ref().map(|grant| grant.origin),
        })
    }
}

#[derive(sqlx::FromRow)]
struct LockedSheet {
    character_id: Uuid,
    account_id: Uuid,
    active: bool,
    mode: String,
    revision: i32,
    build: Value,
    state: Value,
    report: Value,
}

impl LockedSheet {
    async fn playable(&self, tx: &mut Tx<'_>) -> Result<CharacterAccess> {
        let alive = sqlx::query_scalar(
            "SELECT COALESCE((SELECT death_state = 'alive' FROM grimoria.character_sheet_lifecycle
                             WHERE character_id = $1), true)",
        )
        .bind(self.character_id)
        .fetch_one(&mut **tx)
        .await?;
        Ok(CharacterAccess {
            id: self.character_id,
            account_id: self.account_id,
            active: self.active,
            alive,
        })
    }
}

async fn read_private(tx: &mut Tx<'_>, character: Uuid) -> Result<PrivateState> {
    let state: Option<DbJson<PrivateState>> = sqlx::query_scalar(
        "SELECT state FROM grimoria.character_runtime_state WHERE character_id = $1",
    )
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(state.map(|DbJson(state)| state).unwrap_or_default())
}

async fn save(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    state: Option<&Value>,
    private: Option<&PrivateState>,
) -> Result<i32> {
    if let Some(private) = private {
        sqlx::query(
            "INSERT INTO grimoria.character_runtime_state (campaign_id, character_id, state)
             VALUES ($1, $2, $3)
             ON CONFLICT (character_id) DO UPDATE SET state = EXCLUDED.state",
        )
        .bind(campaign)
        .bind(character)
        .bind(DbJson(private))
        .execute(&mut **tx)
        .await?;
    }
    Ok(sqlx::query_scalar(
        "UPDATE grimoria.character_sheets
         SET state = COALESCE($3, state), revision = revision + 1, updated_at = clock_timestamp()
         WHERE campaign_id = $1 AND character_id = $2 RETURNING revision",
    )
    .bind(campaign)
    .bind(character)
    .bind(state)
    .fetch_one(&mut **tx)
    .await?)
}

async fn lock_sheets(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    actor: &GameActor,
    recipient: Option<Uuid>,
    write: bool,
) -> Result<(LockedSheet, Option<LockedSheet>)> {
    let lock = if write {
        "FOR UPDATE OF c, s"
    } else {
        "FOR SHARE OF c, s"
    };
    // Two-character commands take both sheet locks in the same order, even
    // when the same players attempt to give inspiration to one another.
    #[derive(sqlx::FromRow)]
    struct ScopedSheet {
        #[sqlx(flatten)]
        sheet: LockedSheet,
        scoped: bool,
    }
    let mut sheets: Vec<ScopedSheet> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT c.id AS character_id, c.account_id, c.status = 'active' AS active, s.mode, s.revision,
                s.build, s.state, COALESCE(s.evaluation, '{{}}'::jsonb) AS report,
                EXISTS (SELECT FROM grimoria.catalog_references p JOIN grimoria.catalog_entries e USING(release_id,entry_id,revision)
                        WHERE p.campaign_id=s.campaign_id AND p.character_id=s.character_id AND e.operational) AS scoped
         FROM grimoria.characters c
         JOIN grimoria.character_sheets s ON (s.campaign_id, s.character_id) = (c.campaign_id, c.id)
         LEFT JOIN grimoria.memberships m ON (m.campaign_id, m.account_id) = (c.campaign_id, c.account_id)
         WHERE c.campaign_id = $1 AND (
             (c.id = $2 AND ($3 OR c.account_id = $4))
             OR ($5::uuid IS NOT NULL AND c.id <> $2
                AND m.role = 'player' AND m.revoked_at IS NULL
                AND c.status = 'active'
                AND grimoria.character_reveal_target(c.reveal_target_id, m.joined_at) = $5
                AND EXISTS (SELECT 1 FROM grimoria.accounts a WHERE a.id = c.account_id AND NOT a.suspended))
         )
         ORDER BY c.id {lock}"
    )))
    .bind(campaign)
    .bind(character)
    .bind(actor.is_dm)
    .bind(actor.account_id)
    .bind(recipient)
    .fetch_all(&mut **tx)
    .await?;
    let index = sheets
        .iter()
        .position(|row| row.sheet.character_id == character)
        .ok_or_else(Problem::missing)?;
    let ScopedSheet {
        sheet: mut owner,
        scoped,
    } = sheets.swap_remove(index);
    if scoped {
        crate::platform::builder::storage::redact_operational_grants(
            tx,
            campaign,
            actor.account_id,
            actor.is_dm,
            character,
            &mut owner.report,
        )
        .await?;
    }
    Ok((owner, sheets.pop().map(|row| row.sheet)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Recipient {
    id: Uuid,
    name: String,
}

async fn recipients(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    owner: Uuid,
) -> Result<Vec<Recipient>> {
    // Reuse the participant projection so suggestions never reveal private names
    // or the inspiration balance of another character.
    let people = sqlx::query_as::<_, PersonView>(include_str!("../../people/project.sql"))
        .bind(campaign)
        .bind(actor.account_id)
        .fetch_all(&mut **tx)
        .await?;
    Ok(people
        .into_iter()
        .filter(|person| person.account_id != owner)
        .filter_map(|person| {
            let id = person.reveal_target_id?;
            Some(Recipient {
                id,
                name: person.display_name,
            })
        })
        .collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InspirationView {
    available: bool,
    excess: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<EntryRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<InspirationOrigin>,
    recipients: Vec<Recipient>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ResourceView {
    #[serde(flatten)]
    pool: Pool,
    #[serde(skip_serializing_if = "Option::is_none")]
    can_spend: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View {
    revision: i32,
    membership_epoch: Uuid,
    session_id: Option<Uuid>,
    resources: Vec<ResourceView>,
    inspiration: InspirationView,
    portent: Vec<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    d20_substitutions: Vec<d20_substitution::PoolView>,
    prepared_spells: Vec<rest_rules::PreparedSpells>,
    temporary_proficiencies: Vec<rest_rules::rest_choice::ProficiencyView>,
    favorites: Vec<Favorite>,
    eligible_favorites: Vec<Favorite>,
    conversions: Vec<Conversion>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    bonus_recoveries: Vec<resource_recovery::BonusView>,
    can_reset_conversion: bool,
    can_grant_resourceful: bool,
    activations: Vec<activation::View>,
    transformations: Vec<Value>,
    capabilities: BTreeMap<RuntimeAction, bool>,
}

async fn view(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<View>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, false).await?;
    let access = sheet.playable(&mut tx).await?;
    let permissions = policy::effective(&mut tx, campaign, &actor, &access).await?;
    let private = read_private(&mut tx, character).await?;
    let references =
        sheet_references(&mut tx, campaign, actor.account_id, actor.is_dm, character).await?;
    let inventory = equipment::sheet_items(&mut tx, campaign, character).await?;
    let legacy = inventory.legacy_state(character, &sheet.state);
    let mut resources = resources::visible_pools(&legacy, &sheet.report, &references);
    resources.extend(equipment::pools_from(&mut tx, campaign, &actor, inventory.owned()).await?);
    let eligible_favorites =
        offense::candidates(&mut tx, campaign, &actor, &sheet, &references, &inventory).await?;
    let favorites = eligible_favorites
        .iter()
        .filter(|favorite| private.favorites.contains(&favorite.id))
        .cloned()
        .collect();
    let recipients = if private.excess_inspiration.is_some()
        && permissions.runtime[&RuntimeAction::AssignInspiration]
    {
        recipients(&mut tx, campaign, &actor, access.account_id).await?
    } else {
        Vec::new()
    };
    let declared = resource_conversions::qualified(&mut tx, &sheet, &references).await?;
    let wild_resurgence = active_capability(&sheet.report, &references, resources::WILD_RESURGENCE)
        .filter(|source| !declared.replaces_legacy(source));
    let rest_conversion_pending = wild_resurgence.is_some()
        && rest::pending_resource_choice(&mut tx, campaign, &sheet, None).await?;
    let mut conversions = wild_resurgence
        .filter(|_| permissions.runtime[&RuntimeAction::Convert] && !rest_conversion_pending)
        .map(|source| resources::conversions(&resources, source, private.wild_shape_to_slot_used))
        .unwrap_or_default();
    let turn = if conversions
        .iter()
        .any(|option| option.id == ConversionId::SlotToWildShape)
        || permissions.runtime[&RuntimeAction::Convert] && declared.reads_turns()
    {
        AbilityCombat::read_own_turn(&mut tx, campaign, character, &actor, false).await?
    } else {
        OwnTurn::Physical
    };
    ConversionTurn::new(turn, private.slot_to_wild_shape_visit).project(&mut conversions);
    let recovery = resource_recovery::qualified(&mut tx, &sheet, &references, &resources).await?;
    if permissions.runtime[&RuntimeAction::Convert] {
        let options = std::mem::take(&mut conversions);
        for conversion in options
            .into_iter()
            .chain(resource_recovery::slot_conversions(&recovery, &resources))
            .chain(declared.offers(&resources, &private, Some(turn), false))
        {
            if !rest::pending_resource_choice(
                &mut tx,
                campaign,
                &sheet,
                Some(conversion.from_resource_id),
            )
            .await?
                && !rest::pending_resource_choice(
                    &mut tx,
                    campaign,
                    &sheet,
                    Some(conversion.to_resource_id),
                )
                .await?
            {
                conversions.push(conversion);
            }
        }
    }
    let bonus_recoveries = resource_recovery::bonus_views(
        &mut tx,
        campaign,
        &actor,
        &sheet,
        &private,
        &permissions,
        &recovery,
    )
    .await?;
    let has_resourceful =
        active_capability(&sheet.report, &references, resources::RESOURCEFUL).is_some();
    let activations = activation::view(
        &mut tx,
        campaign,
        &actor,
        &sheet,
        &references,
        &inventory,
        &resources,
        &permissions.runtime,
    )
    .await?;
    let attuned_books = equipment::spellbooks::attuned_sources(
        &mut tx,
        campaign,
        &actor,
        &sheet,
        inventory.owned(),
    )
    .await?;
    let can_spend_item_charge = permissions.runtime[&RuntimeAction::SpendResource]
        && permissions.inventory[&policy::InventoryAction::Use];
    let view = View {
        revision: sheet.revision,
        membership_epoch: actor.membership_epoch,
        session_id: permissions.session_id,
        resources: resources
            .into_iter()
            .map(|pool| ResourceView {
                can_spend: pool.charge_item.is_some().then_some(can_spend_item_charge),
                pool,
            })
            .collect(),
        inspiration: InspirationView {
            available: private.inspiration.is_some(),
            excess: private.excess_inspiration.is_some(),
            source: private
                .inspiration
                .as_ref()
                .and_then(|grant| grant.reference.clone())
                .filter(|source| {
                    references
                        .iter()
                        .any(|reference| same_reference(reference, source))
                }),
            origin: private.inspiration.as_ref().map(|grant| grant.origin),
            recipients,
        },
        portent: if rest_rules::portent_count(&sheet, &references).is_some() {
            private.portent.clone()
        } else {
            Vec::new()
        },
        d20_substitutions: d20_substitution::owner_view(&mut tx, &sheet, &references, &private)
            .await?,
        prepared_spells: rest_rules::prepared_spells(&sheet, &references, &attuned_books),
        temporary_proficiencies: rest_rules::rest_choice::temporary_training(
            &sheet.state,
            &sheet.report,
            &references,
        )
        .into_iter()
        .filter_map(|reference| {
            let pin = references
                .iter()
                .find(|pin| same_reference(pin, &reference))?;
            Some(rest_rules::rest_choice::ProficiencyView {
                reference,
                name: pin.name.clone(),
            })
        })
        .collect(),
        favorites,
        eligible_favorites,
        conversions,
        bonus_recoveries,
        can_reset_conversion: permissions.runtime[&RuntimeAction::CorrectResource]
            && wild_resurgence.is_some()
            && private.wild_shape_to_slot_used
            && !rest_conversion_pending,
        can_grant_resourceful: permissions.runtime[&RuntimeAction::GrantInspiration]
            && has_resourceful
            && !rest::has_recorded_long_rest(&mut tx, campaign, sheet.character_id).await?,
        activations,
        transformations: form_ability::view(&mut tx, campaign, &actor, &sheet, &references).await?,
        capabilities: permissions.runtime,
    };
    tx.commit().await?;
    Ok(Json(view))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CommandInput {
    protocol_version: u32,
    command_id: Uuid,
    expected_revision: i32,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    operation: Operation,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Operation {
    SpendResource {
        resource_id: Uuid,
        amount: u32,
    },
    RecoverResource {
        resource_id: Uuid,
        amount: u32,
    },
    CorrectResource {
        resource_id: Uuid,
        current: u32,
        maximum: u32,
    },
    Convert {
        conversion_id: ConversionId,
        from_resource_id: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<EntryRef>,
        #[serde(default)]
        confirm_turn: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_turn: Option<AbilityTurn>,
    },
    ConvertResources {
        conversion: resource_conversions::Request,
    },
    ResetConversion,
    RecoverWithAbility {
        source: EntryRef,
        expected_turn: Option<crate::platform::combat::AbilityTurn>,
        confirm_bonus_action: bool,
    },
    RearmRecovery {
        source: EntryRef,
    },
    GrantInspiration {
        #[serde(default)]
        from_resourceful: bool,
    },
    SpendInspiration,
    AssignInspiration {
        recipient_id: Uuid,
    },
    DiscardInspirationExcess,
    SetFavorite {
        favorite_id: String,
        selected: bool,
    },
    ActivateAbility {
        reference: EntryRef,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        expected_turn: Option<crate::platform::combat::AbilityTurn>,
        #[serde(default)]
        confirm_requirements: bool,
        #[serde(default)]
        confirm_bonus_action: bool,
    },
    EndAbility {
        reference: EntryRef,
        event: Option<grimoria_compendium::rules::TableEvent>,
    },
    ActivateForm {
        input: form_ability::Activate,
    },
    LeaveForm {
        reference: EntryRef,
        expected_turn: Option<crate::platform::combat::AbilityTurn>,
        #[serde(default)]
        confirmed_at_table: bool,
    },
    LearnForms {
        reference: EntryRef,
        forms: BTreeSet<EntryRef>,
    },
}

impl Operation {
    fn action(&self) -> RuntimeAction {
        match self {
            Self::SpendResource { .. } => RuntimeAction::SpendResource,
            Self::RecoverResource { .. } => RuntimeAction::RecoverResource,
            Self::CorrectResource { .. } | Self::ResetConversion | Self::RearmRecovery { .. } => {
                RuntimeAction::CorrectResource
            }
            Self::Convert { .. } | Self::ConvertResources { .. } => RuntimeAction::Convert,
            Self::GrantInspiration { .. } => RuntimeAction::GrantInspiration,
            Self::SpendInspiration => RuntimeAction::SpendInspiration,
            Self::AssignInspiration { .. } | Self::DiscardInspirationExcess => {
                RuntimeAction::AssignInspiration
            }
            Self::SetFavorite { .. } => RuntimeAction::SetFavorite,
            Self::ActivateAbility { .. } | Self::RecoverWithAbility { .. } => {
                RuntimeAction::ActivateAbility
            }
            Self::EndAbility { .. } => RuntimeAction::EndAbility,
            Self::ActivateForm { .. } | Self::LearnForms { .. } => RuntimeAction::ActivateAbility,
            Self::LeaveForm { .. } => RuntimeAction::EndAbility,
        }
    }

    fn event_kind(&self) -> &'static str {
        match self {
            Self::SpendResource { .. } => "character.resource_spent",
            Self::RecoverResource { .. } => "character.resource_recovered",
            Self::CorrectResource { .. } => "character.resource_corrected",
            Self::Convert { .. } | Self::ConvertResources { .. } => "character.resource_converted",
            Self::ResetConversion => "character.resource_conversion_recovered",
            Self::RecoverWithAbility { .. } => "character.resource_ability_used",
            Self::RearmRecovery { .. } => "character.resource_ability_rearmed",
            Self::GrantInspiration { .. } => "character.inspiration_granted",
            Self::SpendInspiration => "character.inspiration_spent",
            Self::AssignInspiration { .. } => "character.inspiration_assigned",
            Self::DiscardInspirationExcess => "character.inspiration_discarded",
            Self::SetFavorite { .. } => "character.favorite_changed",
            Self::ActivateAbility { .. } => "character.ability_activated",
            Self::EndAbility { .. } => "character.ability_ended",
            Self::ActivateForm { .. } => "character.form_activated",
            Self::LeaveForm { .. } => "character.form_ended",
            Self::LearnForms { .. } => "character.forms_learned",
        }
    }
}

async fn command(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<CommandInput>, JsonRejection>,
) -> Result<Json<Value>> {
    let Json(input) =
        input.map_err(|_| Problem::bad("Controlla i dati del comando della scheda."))?;
    runtime_timing::command("received", input.command_id, None);
    let (mut tx, actor) = begin(&pool, &headers, campaign).await?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let result = command_tx(&mut tx, campaign, character, &actor, input).await?;
    commit(tx, &meta, &result).await?;
    Ok(Json(result))
}

pub(in crate::platform) async fn grant_narrative_inspiration(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    actor: &GameActor,
    command_id: Uuid,
) -> Result<()> {
    let revision = sqlx::query_scalar(
        "SELECT revision FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?;
    let session = super::live_session(tx, campaign).await?;
    command_tx(
        tx,
        campaign,
        character,
        actor,
        CommandInput {
            protocol_version: 1,
            command_id,
            expected_revision: revision,
            expected_session_id: session,
            expected_membership_epoch: actor.membership_epoch,
            operation: Operation::GrantInspiration {
                from_resourceful: false,
            },
        },
    )
    .await?;
    Ok(())
}

async fn command_tx(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    actor: &GameActor,
    input: CommandInput,
) -> Result<Value> {
    crate::platform::catalog::provenance::ensure_safe(tx, campaign).await?;
    require_module_tx(tx, campaign, "character-builder").await?;
    let combat = if matches!(
        input.operation,
        Operation::ActivateAbility { .. }
            | Operation::ActivateForm { .. }
            | Operation::LeaveForm { .. }
            | Operation::RecoverWithAbility { .. }
    ) {
        AbilityCombat::read(tx, campaign, character, actor, true).await?
    } else {
        None
    };
    let own_turn = if matches!(
        input.operation,
        Operation::Convert {
            conversion_id: ConversionId::SlotToWildShape,
            ..
        } | Operation::ConvertResources { .. }
    ) {
        AbilityCombat::read_own_turn(tx, campaign, character, actor, true).await?
    } else {
        OwnTurn::Physical
    };
    // Inventory commands also lock the owning sheet before moving or updating
    // item rows. The sheet lock alone serializes these single-sheet balances.
    let recipient_id = match &input.operation {
        Operation::AssignInspiration { recipient_id } => Some(*recipient_id),
        _ => None,
    };
    let (mut sheet, recipient) =
        lock_sheets(tx, campaign, character, actor, recipient_id, true).await?;
    let access = sheet.playable(tx).await?;
    let session_id = policy::authorize(
        tx,
        campaign,
        actor,
        &access,
        policy::Action::Runtime(input.operation.action()),
        input.expected_session_id,
    )
    .await?;
    require_enrollment(actor, input.expected_membership_epoch)?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let kind = input.operation.event_kind();
    if let Some(outcome) = reserve(tx, campaign, actor, &meta, kind, &(character, &input)).await? {
        return Ok(outcome);
    }
    if sheet.revision != input.expected_revision {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "revision_conflict",
            "Le risorse della scheda sono cambiate. Aggiorna i dati e riprova.",
        ));
    }

    if super::transformation::object::is_effective(&sheet.state)
        && matches!(
            input.operation,
            Operation::ActivateAbility { .. }
                | Operation::ActivateForm { .. }
                | Operation::RecoverWithAbility { .. }
                | Operation::SpendResource { .. }
                | Operation::Convert { .. }
                | Operation::ConvertResources { .. }
        )
    {
        return Err(Problem::conflict(
            "La forma oggetto non può usare capacità della creatura.",
        ));
    }

    if matches!(
        input.operation,
        Operation::Convert {
            conversion_id: ConversionId::SlotToWildShape | ConversionId::WildShapeToSlot,
            ..
        } | Operation::ResetConversion
    ) && rest::pending_resource_choice(tx, campaign, &sheet, None).await?
    {
        return Err(Problem::conflict(
            "Completa o salta la conversione dalla sezione del riposo.",
        ));
    }
    if let Operation::SpendResource { resource_id, .. }
    | Operation::RecoverResource { resource_id, .. } = input.operation
        && rest::pending_resource_choice(tx, campaign, &sheet, Some(resource_id)).await?
    {
        return Err(Problem::conflict(
            "Questa risorsa sarà disponibile dopo aver risolto la relativa scelta del riposo.",
        ));
    }
    if matches!(
        input.operation,
        Operation::GrantInspiration {
            from_resourceful: true
        }
    ) && rest::has_recorded_long_rest(tx, campaign, character).await?
    {
        return Err(Problem::conflict(
            "La concessione di Intraprendente viene registrata dal riposo lungo.",
        ));
    }
    let mut private = read_private(tx, character).await?;
    // Only the operation touching two sheets can change another character.
    // The pair of events keeps both histories private and uses the same receipt.
    if let Operation::AssignInspiration { .. } = input.operation {
        let target = recipient.ok_or_else(ineligible_recipient)?;
        let target_access = target.playable(tx).await?;
        if !target_access.playable() {
            return Err(ineligible_recipient());
        }
        let mut target_state = read_private(tx, target.character_id).await?;
        if target_state.inspiration.is_some() {
            return Err(ineligible_recipient());
        }
        let before = target_state.inspiration_history();
        target_state.inspiration = Some(InspirationGrant {
            origin: InspirationOrigin::Assignment,
            reference: None,
        });
        let source_before = private.inspiration_history();
        private.excess_inspiration.take().ok_or_else(no_excess)?;
        save(tx, campaign, target.character_id, None, Some(&target_state)).await?;
        record_event(
            tx,
            campaign,
            actor,
            GameEvent {
                kind: "character.inspiration_received",
                session_id,
                character_id: Some(target.character_id),
                command_id: Some(meta.command_id),
                before,
                after: target_state.inspiration_history(),
                disclosure: None,
            },
        )
        .await?;
        changed_for_character(tx, campaign, target.account_id, "character.sheet_changed").await?;
        let source_after = private.inspiration_history();
        let result = finish(
            tx,
            campaign,
            actor,
            &sheet,
            &meta,
            session_id,
            kind,
            Mutation::Private {
                before: source_before,
                after: source_after,
            },
            &private,
        )
        .await?;
        return Ok(result);
    }

    let references =
        sheet_references(tx, campaign, actor.account_id, actor.is_dm, character).await?;
    let change = match &input.operation {
        Operation::ActivateAbility {
            reference,
            expected_turn,
            confirm_requirements,
            confirm_bonus_action,
        } => {
            activation::activate(
                tx,
                campaign,
                actor,
                &mut sheet,
                &access,
                &references,
                reference,
                combat,
                *expected_turn,
                *confirm_requirements,
                *confirm_bonus_action,
            )
            .await?
        }
        Operation::EndAbility { reference, event } => {
            activation::end(&mut sheet, &references, reference, *event)?
        }
        Operation::RecoverWithAbility {
            source,
            expected_turn,
            confirm_bonus_action,
        } => {
            resource_recovery::apply_bonus(
                tx,
                campaign,
                actor,
                &mut sheet,
                &mut private,
                &references,
                combat,
                resource_recovery::BonusCommand {
                    source,
                    expected_turn: *expected_turn,
                    confirmed: *confirm_bonus_action,
                },
            )
            .await?
        }
        Operation::RearmRecovery { source } => {
            resource_recovery::rearm(tx, &sheet, &mut private, &references, source).await?
        }
        Operation::ActivateForm { input } => {
            form_ability::activate(
                tx,
                campaign,
                actor,
                &mut sheet,
                &access,
                &references,
                meta.command_id,
                input,
                combat,
            )
            .await?
        }
        Operation::LeaveForm {
            reference,
            expected_turn,
            confirmed_at_table,
        } => {
            form_ability::leave(
                tx,
                campaign,
                actor,
                &mut sheet,
                reference,
                *expected_turn,
                *confirmed_at_table,
                combat,
            )
            .await?
        }
        Operation::LearnForms { reference, forms } => {
            form_ability::learn(
                tx,
                campaign,
                actor,
                &mut sheet,
                &references,
                reference,
                forms,
            )
            .await?
        }
        _ => {
            apply(
                tx,
                campaign,
                actor,
                &input.operation,
                &mut sheet,
                &mut private,
                &references,
                own_turn,
            )
            .await?
        }
    };
    let result = finish(
        tx, campaign, actor, &sheet, &meta, session_id, kind, change, &private,
    )
    .await?;
    Ok(result)
}

async fn commit(tx: Tx<'_>, meta: &CommandMeta, result: &Value) -> Result<()> {
    let revision = result["revision"]
        .as_i64()
        .and_then(|revision| i32::try_from(revision).ok());
    runtime_timing::command("commit_started", meta.command_id, revision);
    tx.commit().await?;
    runtime_timing::command("committed", meta.command_id, revision);
    Ok(())
}

fn ineligible_recipient() -> Problem {
    Problem::conflict("Il destinatario non può ricevere questa concessione.")
}

fn no_excess() -> Problem {
    Problem::conflict("Nessuna concessione in eccedenza.")
}

enum Mutation {
    Resources {
        before: Value,
        after: Value,
        update_private: bool,
    },
    Private {
        before: Value,
        after: Value,
    },
}

async fn apply(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    operation: &Operation,
    sheet: &mut LockedSheet,
    private: &mut PrivateState,
    references: &[SheetReference],
    own_turn: OwnTurn,
) -> Result<Mutation> {
    let balance = match *operation {
        Operation::SpendResource {
            resource_id,
            amount,
        } => Some((resource_id, BalanceChange::Spend(amount))),
        Operation::RecoverResource {
            resource_id,
            amount,
        } => Some((resource_id, BalanceChange::Recover(amount))),
        Operation::CorrectResource {
            resource_id,
            current,
            maximum,
        } => Some((resource_id, BalanceChange::Correct { current, maximum })),
        _ => None,
    };
    if let Some((resource_id, change)) = balance {
        let stored = resources::rows(&sheet.state["resources"]).any(|row| {
            row["itemChargeFor"].is_null()
                && row["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()) == Some(resource_id)
        });
        let (before, after) = if stored {
            let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
            resources::update_balance(&pools, &mut sheet.state, resource_id, change)?
        } else if let Some(values) =
            equipment::apply_balance(tx, campaign, actor, sheet, resource_id, change).await?
        {
            changed_for_character(tx, campaign, sheet.account_id, "inventory.changed").await?;
            values
        } else {
            let legacy = equipment::legacy_pool_state(tx, sheet.character_id, &sheet.state).await?;
            let pools = resources::visible_pools(&legacy, &sheet.report, references);
            if matches!(change, BalanceChange::Spend(_))
                && pools
                    .iter()
                    .any(|pool| pool.id == resource_id && pool.charge_item.is_some())
            {
                equipment::require_item_charge_use(tx, campaign, actor, sheet).await?;
            }
            resources::update_balance(&pools, &mut sheet.state, resource_id, change)?
        };
        return Ok(Mutation::Resources {
            before,
            after,
            update_private: false,
        });
    }
    match *operation {
        Operation::ConvertResources { ref conversion } => {
            for pool in [conversion.from_resource_id, conversion.to_resource_id] {
                if rest::pending_resource_choice(tx, campaign, sheet, Some(pool)).await? {
                    return Err(Problem::conflict(
                        "Completa prima la relativa scelta del riposo.",
                    ));
                }
            }
            let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
            let declared = resource_conversions::qualified(tx, sheet, references).await?;
            declared.apply(
                conversion,
                &pools,
                &mut sheet.state,
                private,
                own_turn,
                false,
            )
        }
        Operation::Convert {
            conversion_id,
            from_resource_id,
            ref source,
            confirm_turn,
            expected_turn,
        } => {
            let visit = if conversion_id == ConversionId::SlotToWildShape {
                ConversionTurn::new(own_turn, private.slot_to_wild_shape_visit)
                    .claim(expected_turn, confirm_turn)?
            } else {
                None
            };
            let pools = resources::visible_pools(&sheet.state, &sheet.report, references);
            let conversions = if conversion_id == ConversionId::SlotToResource {
                let recovery = resource_recovery::qualified(tx, sheet, references, &pools).await?;
                resource_recovery::slot_conversions(&recovery, &pools)
            } else {
                let declared = resource_conversions::qualified(tx, sheet, references).await?;
                let definition =
                    active_capability(&sheet.report, references, resources::WILD_RESURGENCE)
                        .filter(|source| !declared.replaces_legacy(source))
                        .ok_or_else(Problem::missing)?;
                resources::conversions(&pools, definition, private.wild_shape_to_slot_used)
            };
            let conversion = conversions
                .iter()
                .find(|row| {
                    row.matches(conversion_id, from_resource_id)
                        && (conversion_id != ConversionId::SlotToResource
                            || source.as_ref() == Some(&row.source))
                })
                .ok_or_else(|| {
                    Problem::conflict("La conversione non è disponibile con questi saldi.")
                })?;
            if rest::pending_resource_choice(tx, campaign, sheet, Some(conversion.from_resource_id))
                .await?
                || rest::pending_resource_choice(
                    tx,
                    campaign,
                    sheet,
                    Some(conversion.to_resource_id),
                )
                .await?
            {
                return Err(Problem::conflict(
                    "Completa prima la relativa scelta del riposo.",
                ));
            }
            let (before, after) = conversion.apply(&pools, &mut sheet.state)?;
            let used = matches!(conversion_id, ConversionId::WildShapeToSlot);
            if used {
                private.wild_shape_to_slot_used = true;
            }
            if visit.is_some() {
                private.slot_to_wild_shape_visit = visit;
            }
            Ok(Mutation::Resources {
                before,
                after,
                update_private: used || visit.is_some(),
            })
        }
        Operation::ResetConversion => {
            if active_capability(&sheet.report, references, resources::WILD_RESURGENCE).is_none() {
                return Err(Problem::missing());
            }
            if !private.wild_shape_to_slot_used {
                return Err(Problem::conflict("La conversione è già disponibile."));
            }
            private.wild_shape_to_slot_used = false;
            let (before, after): (Vec<_>, Vec<_>) =
                resources::settle_created_slots(&mut sheet.state)
                    .into_iter()
                    .unzip();
            if !before.is_empty() {
                Ok(Mutation::Resources {
                    before: json!({"wildShapeToSlotUsed":true,"resources":before}),
                    after: json!({"wildShapeToSlotUsed":false,"resources":after}),
                    update_private: true,
                })
            } else {
                Ok(Mutation::Private {
                    before: json!({"wildShapeToSlotUsed":true}),
                    after: json!({"wildShapeToSlotUsed":false}),
                })
            }
        }
        Operation::GrantInspiration { from_resourceful } => {
            let grant = if from_resourceful {
                let source = active_capability(&sheet.report, references, resources::RESOURCEFUL)
                    .ok_or_else(Problem::missing)?;
                InspirationGrant {
                    origin: InspirationOrigin::Resourceful,
                    reference: Some(EntryRef {
                        entry_id: source.entry_id.clone(),
                        pack_id: source.pack_id.clone(),
                        pack_version: source.pack_version.clone(),
                        revision: source.revision,
                    }),
                }
            } else {
                InspirationGrant {
                    origin: InspirationOrigin::DungeonMaster,
                    reference: None,
                }
            };
            let before = private.inspiration_history();
            private.grant(grant)?;
            Ok(Mutation::Private {
                before,
                after: private.inspiration_history(),
            })
        }
        Operation::SpendInspiration => {
            let before = private.inspiration_history();
            private
                .inspiration
                .take()
                .ok_or_else(|| Problem::conflict("Nessuna Ispirazione eroica disponibile."))?;
            Ok(Mutation::Private {
                before,
                after: private.inspiration_history(),
            })
        }
        Operation::DiscardInspirationExcess => {
            let before = private.inspiration_history();
            private.excess_inspiration.take().ok_or_else(no_excess)?;
            Ok(Mutation::Private {
                before,
                after: private.inspiration_history(),
            })
        }
        Operation::SetFavorite {
            ref favorite_id,
            selected,
        } => {
            let inventory = equipment::sheet_items(tx, campaign, sheet.character_id).await?;
            let eligible =
                offense::candidates(tx, campaign, actor, sheet, references, &inventory).await?;
            let favorite = eligible
                .iter()
                .find(|row| row.id == *favorite_id)
                .or_else(|| {
                    // A runtime view opened before lazy legacy seeding may still refer
                    // to the old versioned shortcut until its next refresh.
                    eligible.iter().find(|row| {
                        row.kind == "weapon"
                            && row.reference.as_ref().is_some_and(|reference| {
                                format!("weapon:{}", reference.key()) == *favorite_id
                            })
                    })
                })
                .ok_or_else(Problem::missing)?;
            let was_selected = private.favorites.contains(&favorite.id);
            if selected {
                private.favorites.insert(favorite.id.clone());
            } else {
                private.favorites.remove(&favorite.id);
            }
            Ok(Mutation::Private {
                before: json!({"selected":was_selected}),
                after: json!({"selected":selected}),
            })
        }
        Operation::AssignInspiration { .. }
        | Operation::ActivateAbility { .. }
        | Operation::EndAbility { .. }
        | Operation::RecoverWithAbility { .. }
        | Operation::RearmRecovery { .. }
        | Operation::ActivateForm { .. }
        | Operation::LeaveForm { .. }
        | Operation::LearnForms { .. }
        | Operation::SpendResource { .. }
        | Operation::RecoverResource { .. }
        | Operation::CorrectResource { .. } => Err(Problem::internal()),
    }
}

#[allow(clippy::too_many_arguments)]
async fn finish(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    meta: &CommandMeta,
    session_id: Option<Uuid>,
    kind: &'static str,
    change: Mutation,
    private: &PrivateState,
) -> Result<Value> {
    let (before, after, state, extension) = match change {
        Mutation::Resources {
            before,
            after,
            update_private,
        } => (
            before,
            after,
            Some(&sheet.state),
            update_private.then_some(private),
        ),
        Mutation::Private { before, after } => (before, after, None, Some(private)),
    };
    let revision = save(tx, campaign, sheet.character_id, state, extension).await?;
    let event_id = record_event(
        tx,
        campaign,
        actor,
        GameEvent {
            kind,
            session_id,
            character_id: Some(sheet.character_id),
            command_id: Some(meta.command_id),
            before,
            after,
            disclosure: None,
        },
    )
    .await?;
    let result = json!({"commandId":meta.command_id,"eventId":event_id,"revision":revision});
    complete(tx, campaign, actor, meta, &result).await?;
    runtime_timing::command("outbox_started", meta.command_id, Some(revision));
    changed_for_character(tx, campaign, sheet.account_id, "character.sheet_changed").await?;
    Ok(result)
}

pub(in crate::platform) mod equipment;
