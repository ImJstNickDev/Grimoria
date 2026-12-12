//! Transactional combat rules and per-participant projections.

use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::builder::RuntimeStatistics;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Tx, creature_movement, effect_saves, physical_save_dice};
use crate::platform::{
    Problem, Result,
    builder::storage::{CombatRuntime, combat_runtime},
    game::{
        self, GameActor,
        effects::{
            combat::{Edit, Effects, Tags, sheets},
            timing::{Anchor, Duration},
        },
    },
};

mod economy;
mod health;
pub(super) use crate::platform::game::effects::timing::Boundary;
pub(super) use economy::PaymentPurpose;
use economy::{Configuration, Economy, Movement, Surge, Window, checked_reason};
pub(super) use health::unconditional_resistances;

pub(super) struct Context<'a> {
    pub campaign: Uuid,
    pub encounter: Uuid,
    pub session: Uuid,
    pub actor: &'a GameActor,
    pub command_id: Option<Uuid>,
    pub running: bool,
    pub revised_movement: bool,
    pub frontier: i32,
    pub turn_members: Vec<Uuid>,
    pub bound_creature_controllers: BTreeMap<Uuid, Uuid>,
}

impl Context<'_> {
    pub(super) fn controller(&self, participant: &Value) -> Option<Uuid> {
        uid(participant, "controller").or_else(|| {
            self.bound_creature_controllers
                .get(&uid(participant, "id")?)
                .copied()
        })
    }
}

fn uid(participant: &Value, key: &str) -> Option<Uuid> {
    Uuid::parse_str(participant.get(key)?.as_str()?).ok()
}

fn number(participant: &Value, key: &str) -> Option<u32> {
    participant.get(key)?.as_u64()?.try_into().ok()
}

fn decode<T: serde::de::DeserializeOwned>(payload: Value) -> Result<T> {
    serde_json::from_value(payload).map_err(|_| Problem::bad("Comando delle regole non valido."))
}

fn participant_index(participants: &[Value], id: Uuid) -> Result<usize> {
    participants
        .iter()
        .position(|row| uid(row, "id") == Some(id))
        .ok_or_else(Problem::missing)
}

pub(super) fn action_revision(participant: &Value) -> i32 {
    Economy::read(participant).map_or(0, |economy| economy.revision())
}

pub(super) fn new_encounter(participant: &mut Value) -> Result<()> {
    let mut economy = Economy::read(participant)?;
    economy.reset_encounter();
    economy.store(participant);
    super::creature_actions::on_return(participant)
}

pub(super) fn advance_action_revision(participant: &mut Value) -> Result<()> {
    let mut economy = Economy::read(participant)?;
    economy.changed();
    economy.store(participant);
    Ok(())
}

pub(super) fn creature_health_mode(
    participant: &Value,
) -> Result<grimoria_compendium::hit_points::Mode> {
    Ok(health::rules(participant)?.mode)
}

pub(super) fn condition_names(participant: &Value) -> Vec<String> {
    Effects::read(participant.get("ruleEffects"))
        .map_or_else(|_| Vec::new(), |effects| effects.names())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HealthInput {
    cast_result: Option<crate::platform::game::CastResultLink>,
    creature_action_result_id: Option<Uuid>,
    attack_roll: Option<super::retaliations::NarrativeAttack>,
    #[serde(default)]
    typed_hit_feats: Vec<super::typed_hit_feats::Choice>,
    within_five_feet: Option<bool>,
    participant_id: Uuid,
    operation: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LifeInput {
    participant_id: Uuid,
    dead: bool,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreatureEffectSaveInput {
    participant_id: Uuid,
    opportunity_id: Uuid,
    dc: Option<i32>,
    total: Option<i32>,
    expected_physical_dice: Option<String>,
    expected_mode: Option<physical_save_dice::Mode>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ConditionInput {
    participant_id: Uuid,
    operation: ConditionOperation,
    effect_id: Option<Uuid>,
    effect: Option<Value>,
    expected_sheet_revision: Option<i32>,
    #[serde(default)]
    override_immunity: bool,
    defense_attestation: Option<ConditionDefenseAttestation>,
    reason: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum ConditionDefenseAttestation {
    EffectState {
        effect_target: String,
        active: bool,
    },
    RoleSource {
        role: String,
        role_participant_id: Uuid,
        effect_source_id: Uuid,
    },
}

impl ConditionDefenseAttestation {
    fn evidence(
        &self,
        participants: &[Value],
        target: Uuid,
    ) -> Result<health::ConditionEvidence<'_>> {
        Ok(match self {
            Self::EffectState {
                effect_target,
                active,
            } => health::ConditionEvidence::EffectState(effect_target, *active),
            Self::RoleSource {
                role,
                role_participant_id,
                effect_source_id,
            } => {
                participant_index(participants, *role_participant_id)?;
                participant_index(participants, *effect_source_id)?;
                health::ConditionEvidence::RoleSource {
                    role,
                    source_has_role: role_participant_id == effect_source_id,
                    target_has_role: *role_participant_id == target,
                }
            }
        })
    }
}

#[cfg(test)]
mod condition_attestation_tests {
    use super::*;

    #[test]
    fn role_and_effect_origin_use_live_participant_identifiers() {
        let [target, custodian, stranger, missing] = [1_u128, 2, 3, 4].map(Uuid::from_u128);
        let encounter = [target, custodian, stranger].map(|id| json!({"id":id}));
        let evidence = |role_participant_id, effect_source_id| {
            let attestation = ConditionDefenseAttestation::RoleSource {
                role: "crystal-custodian".to_owned(),
                role_participant_id,
                effect_source_id,
            };
            attestation
                .evidence(&encounter, target)
                .map(|evidence| match evidence {
                    health::ConditionEvidence::RoleSource {
                        role: "crystal-custodian",
                        source_has_role,
                        target_has_role,
                    } => (source_has_role, target_has_role),
                    _ => panic!("expected a role and origin comparison"),
                })
        };
        assert_eq!(evidence(custodian, custodian).unwrap(), (true, false));
        assert_eq!(evidence(custodian, stranger).unwrap(), (false, false));
        assert_eq!(evidence(target, custodian).unwrap(), (false, true));
        assert!(evidence(custodian, missing).is_err());
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ConditionOperation {
    Apply,
    Correct,
    End,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AnchorInput {
    participant_id: Uuid,
    effect_id: Uuid,
    rounds: u32,
    anchor: Anchor,
    anchor_participant_id: Option<Uuid>,
    expected_sheet_revision: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResumeInput {
    participant_id: Uuid,
    effect_id: Uuid,
    anchor_participant_id: Option<Uuid>,
    expected_sheet_revision: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EndInput {
    participant_id: Uuid,
    effect_id: Uuid,
    expected_sheet_revision: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EndCreatureForm {
    participant_id: Uuid,
    effect_id: Uuid,
}

pub(super) fn heal_creature(participant: &mut Value, amount: u16) -> Result<Value> {
    health::apply(
        participant,
        &health::decode(json!({"kind":"heal","amount":amount}))?,
    )
}

pub(super) fn grant_creature_temporary(
    participant: &mut Value,
    amount: u32,
    replace: bool,
) -> Result<Value> {
    health::apply(
        participant,
        &game::hp::Operation::GrantTemporary { amount, replace },
    )
}

pub(super) async fn preview(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &[Value],
    payload: Value,
    revision: i32,
) -> Result<Value> {
    let input: HealthInput = decode(payload)?;
    let index = participant_index(participants, input.participant_id)?;
    let mut operation = health::decode(input.operation)?;
    if !input.typed_hit_feats.is_empty() {
        if input.cast_result.is_some() || input.creature_action_result_id.is_some() {
            return Err(Problem::bad(
                "Per i benefici del colpo collega un solo tiro di attacco.",
            ));
        }
        let link = input
            .attack_roll
            .ok_or_else(|| Problem::bad("Collega il tiro fisico."))?;
        let origin = super::retaliations::narrative_hit(
            tx,
            context,
            participants,
            input.participant_id,
            link,
            input.within_five_feet,
            &mut operation,
            false,
        )
        .await?;
        super::typed_hit_feats::apply(
            tx,
            context,
            &mut participants.to_vec(),
            input.participant_id,
            Some(&origin),
            &mut operation,
            input.typed_hit_feats,
            false,
        )
        .await?;
    }
    health::preview(&participants[index], &operation, revision)
}

pub(super) async fn command(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    kind: &str,
    payload: Value,
) -> Result<Value> {
    if !matches!(kind, "economy" | "endCreatureForm") && !context.actor.is_dm {
        return Err(Problem::forbidden());
    }
    match kind {
        "economy" => {
            let input: Movement = decode(payload)?;
            if input.restores_or_corrects() && !context.actor.is_dm {
                return Err(Problem::forbidden());
            }
            let participant =
                &mut participants[participant_index(participants, input.participant())?];
            apply_economy(tx, context, participant, input).await
        }
        "configureEconomy" => {
            let input: Configuration = decode(payload)?;
            let participant =
                &mut participants[participant_index(participants, input.participant())?];
            let mut economy = Economy::read(participant)?;
            let detail = economy.configure(input)?;
            economy.store(participant);
            Ok(detail)
        }
        "creatureHp" => {
            let input: HealthInput = decode(payload)?;
            let index = participant_index(participants, input.participant_id)?;
            if !super::suppression::present(&participants[index]) {
                return Err(Problem::conflict("La creatura è temporaneamente assente."));
            }
            let mut operation = health::decode(input.operation)?;
            if [
                input.cast_result.is_some(),
                input.attack_roll.is_some(),
                input.creature_action_result_id.is_some(),
            ]
            .into_iter()
            .filter(|linked| *linked)
            .count()
                > 1
            {
                return Err(Problem::bad("Collega una sola fonte del danno."));
            }
            let origin = if let Some(result_id) = input.creature_action_result_id {
                let result = super::creature_action_results::register(
                    tx,
                    context.campaign,
                    Some(context.session),
                    context.actor,
                    result_id,
                    super::creature_action_results::Recipient::Creature {
                        encounter: context.encounter,
                        participant: input.participant_id,
                    },
                    &mut operation,
                    context.command_id.ok_or_else(Problem::internal)?,
                )
                .await?;
                Some(super::retaliations::Origin::creature(
                    result_id,
                    result,
                    input.within_five_feet,
                )?)
            } else if let Some(link) = input.attack_roll {
                Some(
                    super::retaliations::narrative_hit(
                        tx,
                        context,
                        participants,
                        input.participant_id,
                        link,
                        input.within_five_feet,
                        &mut operation,
                        true,
                    )
                    .await?,
                )
            } else {
                None
            };
            if input.within_five_feet.is_some()
                && !origin
                    .as_ref()
                    .is_some_and(super::retaliations::Origin::is_attack)
            {
                return Err(Problem::bad("La distanza richiede un attacco registrato."));
            }
            let feat_benefits = super::typed_hit_feats::apply(
                tx,
                context,
                participants,
                input.participant_id,
                origin.as_ref(),
                &mut operation,
                input.typed_hit_feats,
                true,
            )
            .await?;
            let participant = &mut participants[index];
            let object_body = game::transformation::object::is_effective(participant);
            let mut outcome = health::apply(participant, &operation)?;
            if !feat_benefits.is_empty() {
                outcome["after"]["typedHitFeats"] = json!(feat_benefits);
                outcome["_dmDetails"] = json!(true);
            }
            if !object_body && let Some(origin) = origin {
                let queued = super::retaliations::open(
                    tx,
                    context,
                    input.participant_id,
                    origin,
                    &outcome["after"]["parts"],
                )
                .await?;
                if !queued.is_empty() {
                    outcome["after"]["retaliations"] = json!(queued);
                }
            }
            if let Some(link) = &input.cast_result {
                let recipient = crate::platform::game::HealthRecipient::Creature {
                    participant: input.participant_id,
                    presentation: uid(participant, "presentationId")
                        .unwrap_or(input.participant_id),
                };
                link.register(
                    tx,
                    context.campaign,
                    Some(context.session),
                    context.actor,
                    recipient,
                    operation.cast_decision(
                        &outcome["before"]["hitPoints"],
                        &outcome["after"]["hitPoints"],
                        &outcome["after"]["totalDamage"],
                    )?,
                    context.command_id.ok_or_else(Problem::internal)?,
                )
                .await?;
            }

            if !object_body
                && outcome["after"]["totalDamage"]
                    .as_u64()
                    .is_some_and(|total| total > 0)
            {
                let mut effects = Effects::read(participant.get("ruleEffects"))?;
                let ended = effects.end_on_damage_creature(&creature_consequence_duration(
                    context,
                    input.participant_id,
                    false,
                ));
                if ended > 0 {
                    participant["ruleEffects"] = effects.value();
                    advance_action_revision(participant)?;
                    outcome["after"]["effectsEndedOnDamage"] = json!(ended);
                }
                super::damage_reactions::observe(
                    context,
                    participants,
                    index,
                    &outcome["after"]["parts"],
                )?;
            }
            Ok(outcome)
        }
        "creatureLife" => {
            let input: LifeInput = decode(payload)?;
            let participant =
                &mut participants[participant_index(participants, input.participant_id)?];
            if game::transformation::object::is_effective(participant) {
                return Err(Problem::conflict(
                    "Registra la distruzione della forma attraverso i suoi punti ferita.",
                ));
            }
            let reason = checked_reason(&input.reason)?;
            let before = health::points(participant)?;
            let was_dead = is_dead(participant);
            if input.dead {
                game::transformation::creature::reconcile(participant, true)?;
                participant["hp"] = json!(0);
                participant["temporaryHp"] = json!(0);
                super::creature_actions::clear_temporary_duration(participant);
            }
            participant["dead"] = json!(input.dead);
            advance_action_revision(participant)?;
            Ok(json!({"before":{"dead":was_dead,"hitPoints":before},
                "after":{"dead":input.dead,"hitPoints":health::points(participant)?},"reason":reason}))
        }
        "magicSuppression" => super::suppression::apply(tx, context, participants, payload).await,
        "resolveCreatureEffectSave" => {
            let input: CreatureEffectSaveInput = decode(payload)?;
            let index = participant_index(participants, input.participant_id)?;
            let participant = &participants[index];
            if uid(participant, "characterId").is_some()
                || !super::suppression::present(participant)
                || game::transformation::object::is_effective(participant)
                || is_dead(participant)
                || !context.running
            {
                return Err(Problem::conflict(
                    "Il tiro della creatura non è disponibile.",
                ));
            }
            let effects = Effects::read(participant.get("ruleEffects"))?;
            let link = effect_saves::lock_creature(
                tx,
                context.encounter,
                input.participant_id,
                input.opportunity_id,
                &effects,
            )
            .await?;
            let receipt = physical_save_dice::confirm(
                tx,
                participants,
                physical_save_dice::Subject {
                    context,
                    participant: input.participant_id,
                    ability: link.ability,
                    origin: physical_save_dice::Origin::EffectWindow(input.opportunity_id),
                },
                physical_save_dice::Attestation {
                    total: input.total,
                    expected_token: input.expected_physical_dice.as_deref(),
                    expected_mode: input.expected_mode,
                },
            )
            .await?;
            let (dc, total, success) = if let Some(rolled) = &receipt {
                let dc = input
                    .dc
                    .ok_or_else(|| Problem::bad("Indica la Classe Difficoltà del tiro."))?;
                (Some(dc), Some(rolled.total), rolled.total >= dc)
            } else {
                (None, None, false)
            };
            effect_saves::complete_creature(tx, input.opportunity_id, dc, total).await?;
            if success {
                edit_effect(
                    tx,
                    context,
                    &mut participants[index],
                    Edit::End(link.effect_id),
                    None,
                )
                .await?;
            }
            let mut outcome = json!({"participantId":input.participant_id,"opportunityId":input.opportunity_id,
                "effectId":link.effect_id,"dc":dc,"total":total,"success":success,"_dmDetails":true});
            if let Some(receipt) = receipt {
                outcome["savingThrow"] = json!(receipt);
            } else {
                outcome["automaticFailure"] = json!(true);
            }
            Ok(outcome)
        }
        "condition" => {
            let input: ConditionInput = decode(payload)?;
            let index = participant_index(participants, input.participant_id)?;
            if !matches!(input.operation, ConditionOperation::End)
                && game::transformation::object::participant_effective(
                    tx,
                    context.campaign,
                    &participants[index],
                )
                .await?
            {
                return Err(Problem::conflict(
                    "Questa condizione richiede un bersaglio creatura.",
                ));
            }
            let needs_reason = input.override_immunity || input.defense_attestation.is_some();
            if needs_reason && !context.actor.is_dm {
                return Err(Problem::forbidden());
            }
            if input.override_immunity && input.defense_attestation.is_some() {
                return Err(Problem::bad(
                    "Registra un’attestazione oppure una deroga motivata.",
                ));
            }
            if needs_reason && matches!(&input.operation, ConditionOperation::End) {
                return Err(Problem::bad(
                    "L’attestazione riguarda l’applicazione della condizione.",
                ));
            }
            let evidence = input
                .defense_attestation
                .as_ref()
                .map(|attestation| attestation.evidence(participants, input.participant_id))
                .transpose()?
                .unwrap_or_default();
            let missing = || Problem::bad("Seleziona un effetto e indica l’operazione.");
            let edit = match input.operation {
                ConditionOperation::Apply => Edit::Apply(input.effect.ok_or_else(missing)?),
                ConditionOperation::Correct => Edit::Correct(
                    input.effect_id.ok_or_else(missing)?,
                    input.effect.ok_or_else(missing)?,
                ),
                ConditionOperation::End => Edit::End(input.effect_id.ok_or_else(missing)?),
            };
            let reason = if needs_reason {
                Some(checked_reason(input.reason.as_deref().unwrap_or_default())?)
            } else {
                None
            };
            check_creature_effect_source(
                tx,
                context,
                &participants[index],
                &edit,
                input.override_immunity,
                evidence,
            )
            .await?;
            let mut detail = edit_effect(
                tx,
                context,
                &mut participants[index],
                edit,
                input.expected_sheet_revision,
            )
            .await?;
            if let Some(reason) = reason {
                detail["reason"] = json!(reason);
            }
            if let Some(attestation) = input.defense_attestation {
                detail["defenseAttestation"] = json!(attestation);
                detail["_dmDetails"] = json!(true);
            }
            Ok(detail)
        }
        "anchorEffect" => {
            let input: AnchorInput = decode(payload)?;
            let index = participant_index(participants, input.participant_id)?;
            let anchor = input.anchor_participant_id.unwrap_or(input.participant_id);
            let anchor_subject = &participants[participant_index(participants, anchor)?];
            if !context.running || !(1..=99_999).contains(&input.rounds) {
                return Err(Problem::bad(
                    "Indica i round residui durante un combattimento in corso.",
                ));
            }
            let duration = Duration::new(
                context.encounter,
                anchor,
                uid(anchor_subject, "characterId"),
                input.anchor,
                input.rounds,
            );
            edit_effect(
                tx,
                context,
                &mut participants[index],
                Edit::Anchor(input.effect_id, duration),
                input.expected_sheet_revision,
            )
            .await
        }
        "resumeEffect" => {
            let input: ResumeInput = decode(payload)?;
            if !context.running {
                return Err(Problem::conflict(
                    "Avvia il combattimento per riprendere il conteggio.",
                ));
            }
            resume(tx, context, participants, input).await
        }
        "endEffect" => {
            let input: EndInput = decode(payload)?;
            let index = participant_index(participants, input.participant_id)?;
            edit_effect(
                tx,
                context,
                &mut participants[index],
                Edit::End(input.effect_id),
                input.expected_sheet_revision,
            )
            .await
        }
        "endCreatureForm" => {
            let input: EndCreatureForm = decode(payload)?;
            let participant =
                &mut participants[participant_index(participants, input.participant_id)?];
            if uid(participant, "characterId").is_some()
                || game::transformation::bonus_exit(participant)? != Some(input.effect_id)
            {
                return Err(Problem::missing());
            }
            spend_ability_bonus(tx, context, participant).await?;
            edit_effect(tx, context, participant, Edit::End(input.effect_id), None).await
        }
        _ => Err(Problem::bad("Comando delle regole non valido.")),
    }
}

fn is_dead(participant: &Value) -> bool {
    participant["dead"] == true || participant["life"] == "dead"
}

async fn apply_economy(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: &mut Value,
    input: Movement,
) -> Result<Value> {
    let mechanics = Mechanics::load(tx, context, participant, true).await?;
    let mut economy = Economy::read(participant)?;
    let recordable = input.recordable_pool().map(str::to_owned);
    let pool_id = input.pool_id().to_owned();
    let (detail, resulting_surge) = economy.apply(
        input,
        &mechanics.window(context, participant),
        context.actor.is_dm,
    )?;
    if let Some(used) = resulting_surge {
        let character = uid(participant, "characterId").ok_or_else(Problem::internal)?;
        game::save_action_surge(tx, context.campaign, character, used).await?;
    }
    economy.record_payment(
        &pool_id,
        recordable.and(context.command_id),
        context.frontier,
    );
    economy.store(participant);
    Ok(detail)
}

pub(super) async fn payment(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: &mut Value,
    pool: &str,
    recorded: Option<Uuid>,
    spend: bool,
    purpose: PaymentPurpose,
) -> Result<Value> {
    let mechanics = Mechanics::load(tx, context, participant, spend).await?;
    let window = mechanics.window(context, participant);
    let mut economy = Economy::read(participant)?;
    let id = uid(participant, "id").ok_or_else(Problem::internal)?;
    let (details, surge) = economy.payment(
        id,
        pool,
        recorded,
        context.frontier,
        &window,
        spend,
        purpose,
    )?;
    if spend {
        if let Some(used) = surge {
            let character = uid(participant, "characterId").ok_or_else(Problem::internal)?;
            game::save_action_surge(tx, context.campaign, character, used).await?;
        }
        economy.store(participant);
    }
    Ok(details)
}

pub(super) async fn attack_replacement_payments(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: &Value,
) -> Result<Vec<Value>> {
    let mechanics = Mechanics::load(tx, context, participant, false).await?;
    let window = mechanics.window(context, participant);
    let id = uid(participant, "id").ok_or_else(Problem::internal)?;
    Economy::read(participant)?.attack_replacement_payments(id, context.frontier, &window)
}

pub(super) async fn ability_bonus_available(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: &Value,
) -> Result<bool> {
    let mechanics = Mechanics::load(tx, context, participant, false).await?;
    Ok(Economy::read(participant)?.bonus_available(&mechanics.window(context, participant)))
}

pub(super) async fn spend_ability_bonus(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: &mut Value,
) -> Result<Value> {
    let mechanics = Mechanics::load(tx, context, participant, true).await?;
    let mut economy = Economy::read(participant)?;
    let participant_id = uid(participant, "id").ok_or_else(Problem::internal)?;
    let detail =
        economy.spend_ability_bonus(participant_id, &mechanics.window(context, participant))?;
    economy.store(participant);
    Ok(detail)
}

pub(super) async fn attack_effects(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: &Value,
) -> Result<Effects> {
    match encounter_effects(tx, context, participant).await? {
        Some(effects) => Ok(effects),
        None => Effects::read(None),
    }
}

pub(super) async fn creature_effects(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: &Value,
) -> Result<Effects> {
    encounter_effects(tx, context, participant)
        .await?
        .ok_or_else(Problem::missing)
}

async fn encounter_effects(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: &Value,
) -> Result<Option<Effects>> {
    if let Some(character) = uid(participant, "characterId") {
        return Ok(sheets(tx, context.campaign, &[character], false, None)
            .await?
            .pop()
            .map(|sheet| sheet.effects));
    }
    Effects::read(participant.get("ruleEffects")).map(Some)
}

fn condition_needs_attestation() -> Problem {
    Problem::new(
        axum::http::StatusCode::CONFLICT,
        "manual_condition_required",
        "L’immunità a questa condizione dipende dal contesto. Il Dungeon Master deve attestarlo.",
    )
}

pub(super) async fn immune_to_condition(
    tx: &mut Tx<'_>,
    participant: &Value,
    condition: &str,
) -> Result<bool> {
    match health::condition_immunity(tx, participant, condition, Default::default()).await? {
        health::ConditionImmunity::Applies => Ok(true),
        health::ConditionImmunity::DoesNotApply => Ok(false),
        health::ConditionImmunity::Unresolved => Err(condition_needs_attestation()),
    }
}

pub(super) fn object_health(object: &mut Value, operation: Value) -> Result<Value> {
    health::apply(object, &health::decode(operation)?)
}

pub(super) async fn apply_web_restraint(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &mut Value,
) -> Result<Uuid> {
    let detail = edit_effect(
        tx,
        context,
        member,
        Edit::Apply(json!({"name":"Ragnatela","condition":"restrained",
        "concentration":false,"description":"","modifiers":[]})),
        None,
    )
    .await?;
    uid(&detail["after"], "id").ok_or_else(Problem::internal)
}

pub(super) async fn apply_item_replacement_condition(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &mut Value,
    condition: grimoria_compendium::rules::timed_items::FailedCondition,
) -> Result<Option<Uuid>> {
    if immune_to_condition(tx, member, condition.key()).await? {
        return Ok(None);
    }
    let detail = edit_effect(
        tx,
        context,
        member,
        Edit::Apply(json!({"name":"","condition":condition,
            "concentration":false,"description":"","modifiers":[]})),
        None,
    )
    .await?;
    Ok(uid(&detail["after"], "id"))
}

pub(super) async fn web_restraint_active(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &Value,
    effect_id: Uuid,
) -> Result<bool> {
    Ok(super::suppression::present(member)
        && creature_effects(tx, context, member)
            .await?
            .condition_code(effect_id)
            .as_deref()
            == Some("restrained"))
}

pub(super) async fn end_web_restraint(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &mut Value,
    effect_id: Uuid,
) -> Result<()> {
    end_linked_condition(tx, context, member, effect_id, "restrained").await
}

pub(super) async fn end_linked_condition(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &mut Value,
    effect_id: Uuid,
    condition: &str,
) -> Result<()> {
    end_effect_when(tx, context, member, effect_id, |effects| {
        effects.condition_code(effect_id).as_deref() == Some(condition)
    })
    .await
    .map(|_| ())
}

pub(super) async fn end_effect_when(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &mut Value,
    effect_id: Uuid,
    still_linked: impl FnOnce(&Effects) -> bool,
) -> Result<bool> {
    let (effects, revision) = if let Some(character) = uid(member, "characterId") {
        let sheet = sheets(tx, context.campaign, &[character], true, None)
            .await?
            .pop()
            .ok_or_else(Problem::missing)?;
        (sheet.effects, Some(sheet.revision))
    } else {
        (Effects::read(member.get("ruleEffects"))?, None)
    };
    if !still_linked(&effects) {
        return Ok(false);
    }
    edit_effect(tx, context, member, Edit::End(effect_id), revision).await?;
    Ok(true)
}

pub(super) async fn edit_effect(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: &mut Value,
    edit: Edit,
    expected_revision: Option<i32>,
) -> Result<Value> {
    let change = if let Some(character) = uid(participant, "characterId") {
        let Some(mut sheet) = sheets(tx, context.campaign, &[character], true, None)
            .await?
            .pop()
        else {
            return Err(Problem::missing());
        };
        let permits_unspecified = edit.applies_new_effect() && expected_revision.is_none();
        if !permits_unspecified && expected_revision != Some(sheet.revision) {
            return Err(Problem::new(
                axum::http::StatusCode::CONFLICT,
                "revision_conflict",
                "La scheda è cambiata. Controlla gli effetti aggiornati e riprova.",
            ));
        }
        if !sheet.playable && !matches!(edit, Edit::End(_)) {
            return Err(Problem::forbidden());
        }
        let changes = sheet
            .effects
            .apply_edit(tx, context.campaign, Some(character), edit)
            .await?;
        sheet
            .persist(
                tx,
                context.campaign,
                context.session,
                context.actor,
                context.command_id,
                &changes,
            )
            .await?;
        if sheet.effects.breaks_concentration()
            && let Some(id) = game::concentration::current(tx, context.campaign, character).await?
            && let Some(command) = context.command_id
        {
            game::concentration::finish(
                tx,
                context.actor,
                game::concentration::End {
                    campaign: context.campaign,
                    character,
                    id,
                    session: Some(context.session),
                    command,
                    reason: "incapacitated",
                    bump_caster: false,
                },
            )
            .await?;
        }
        changes
    } else {
        let mut effects = Effects::read(participant.get("ruleEffects"))?;
        let changes = effects.apply_edit(tx, context.campaign, None, edit).await?;
        let id = uid(participant, "id").ok_or_else(Problem::missing)?;
        effects.on_ended_creature(&changes, &creature_consequence_duration(context, id, false));
        participant["ruleEffects"] = effects.value();
        game::transformation::creature::reconcile(participant, false)?;
        changes
    };
    advance_action_revision(participant)?;
    let detail = change[0].detail();
    if let Some(effect_id) = uid(&detail["before"], "id")
        && (detail["after"].is_null() || detail["after"]["condition"] != "restrained")
    {
        super::webs::clear_effect(participant, effect_id)?;
    }
    Ok(detail)
}

async fn resume(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    input: ResumeInput,
) -> Result<Value> {
    let index = participant_index(participants, input.participant_id)?;
    let effects = creature_effects(tx, context, &participants[index]).await?;
    let duration = effects
        .duration(input.effect_id)
        .ok_or_else(Problem::missing)?;
    let anchor = input
        .anchor_participant_id
        .or_else(|| {
            duration.anchor_character_id.and_then(|character| {
                participants
                    .iter()
                    .find(|row| uid(row, "characterId") == Some(character))
                    .and_then(|row| uid(row, "id"))
            })
        })
        .or_else(|| {
            participants
                .iter()
                .any(|row| uid(row, "id") == Some(duration.anchor_participant_id))
                .then_some(duration.anchor_participant_id)
        })
        .ok_or_else(|| Problem::bad("Seleziona l’ancoraggio dell’effetto per questo incontro."))?;
    let anchor_character = uid(
        &participants[participant_index(participants, anchor)?],
        "characterId",
    );
    let edit = Edit::Resume(input.effect_id, context.encounter, anchor, anchor_character);
    edit_effect(
        tx,
        context,
        &mut participants[index],
        edit,
        input.expected_sheet_revision,
    )
    .await
}

async fn check_creature_effect_source(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: &Value,
    edit: &Edit,
    override_immunity: bool,
    evidence: health::ConditionEvidence<'_>,
) -> Result<()> {
    if uid(participant, "characterId").is_some() {
        if evidence.is_supplied() {
            return Err(Problem::bad(
                "L’attestazione richiede la difesa di una creatura.",
            ));
        }
        return Ok(());
    }
    let (Edit::Apply(effect) | Edit::ApplyTimed(effect, _) | Edit::Correct(_, effect)) = edit
    else {
        return Ok(());
    };
    if let Some(reference) = effect
        .get("reference")
        .filter(|reference| !reference.is_null())
    {
        let reference: grimoria_compendium::builder::EntryRef = decode(reference.clone())?;
        let available: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM grimoria.campaign_catalog_entries
             WHERE campaign_id=$1 AND (pack_id,version,entry_id,revision)=($2,$3,$4,$5)
              AND kind IN ('spell','condition','feat','feature','trait','effect'))",
        )
        .bind(context.campaign)
        .bind(reference.pack_id)
        .bind(reference.pack_version)
        .bind(reference.entry_id)
        .bind(reference.revision)
        .fetch_one(&mut **tx)
        .await?;
        if !available {
            return Err(Problem::bad("Fonte dell’effetto non disponibile."));
        }
    }
    let qualified_condition = effect["reference"]["entryId"]
        .as_str()
        .and_then(|id| id.split('.').next_back()?.strip_prefix("condition-"));
    let condition = effect["condition"].as_str().or(qualified_condition);
    if !override_immunity && let Some(condition) = condition {
        match health::condition_immunity(tx, participant, condition, evidence).await? {
            health::ConditionImmunity::Applies => {
                return Err(Problem::conflict(
                    "La creatura è immune a questa condizione. Registra una deroga motivata se il tavolo decide di applicarla.",
                ));
            }
            health::ConditionImmunity::Unresolved => return Err(condition_needs_attestation()),
            health::ConditionImmunity::DoesNotApply => {}
        }
    } else if evidence.is_supplied() {
        return Err(Problem::bad(
            "Seleziona la condizione cui si riferisce l’attestazione.",
        ));
    }
    Ok(())
}

pub(super) async fn boundaries(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    members: &[Uuid],
    boundary: Boundary,
) -> Result<()> {
    if members.is_empty() {
        return Ok(());
    }
    if boundary == Boundary::Start {
        game::equipment::weapon_allocation::expire(
            tx,
            context.campaign,
            context.encounter,
            Some(members),
        )
        .await?;
    }
    let members: BTreeSet<_> = members.iter().copied().collect();
    if boundary == Boundary::Start {
        for owner in participants
            .iter_mut()
            .filter(|row| uid(row, "id").is_some_and(|id| members.contains(&id)))
        {
            let mut economy = Economy::read(owner)?;
            economy.reset_start();
            economy.store(owner);
            super::creature_actions::on_start(owner)?;
        }
    }
    update_durations(tx, context, participants, true, |effects, _| {
        effects.boundary(context.encounter, &members, boundary)
    })
    .await?;
    if let Some(command) = context.command_id {
        game::concentration::tick(
            tx,
            context.actor,
            game::concentration::CombatDuration {
                campaign: context.campaign,
                encounter: context.encounter,
                session: context.session,
                command,
                members: &members,
                boundary,
            },
        )
        .await?;
    }
    super::creature_focus::tick(tx, context, participants, &members, boundary).await?;
    if boundary == Boundary::End {
        let members: Vec<_> = members.iter().copied().collect();
        effect_saves::record_boundary(tx, context, participants, &members).await?;
    }
    Ok(())
}

pub(super) async fn suspend(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    removed: Option<Uuid>,
) -> Result<()> {
    let removed_participants = removed.map(|participant| [participant]);
    game::equipment::weapon_allocation::expire(
        tx,
        context.campaign,
        context.encounter,
        removed_participants.as_ref().map(|ids| ids.as_slice()),
    )
    .await?;
    update_durations(tx, context, participants, false, |effects, id| {
        effects.suspend(context.encounter, removed == Some(id), removed)
    })
    .await?;
    let affected = match removed {
        None => Some(None),
        Some(id) => participants
            .iter()
            .find(|row| uid(row, "id") == Some(id))
            .and_then(|row| uid(row, "characterId"))
            .map(Some),
    };
    if let Some(character) = affected {
        game::sentient_suspend(tx, context.campaign, context.encounter, character).await?;
    }
    game::concentration::suspend(tx, context.campaign, context.encounter, removed).await?;
    effect_saves::close(tx, context, removed).await
}

fn creature_consequence_duration(
    context: &Context<'_>,
    participant: Uuid,
    at_boundary: bool,
) -> Duration {
    if !context.running {
        return Duration::unanchored_participant(participant, Anchor::TurnEnd, 1);
    }
    let remaining = if context.turn_members.contains(&participant) && !at_boundary {
        2
    } else {
        1
    };
    Duration::new(
        context.encounter,
        participant,
        None,
        Anchor::TurnEnd,
        remaining,
    )
}

async fn update_durations(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &mut [Value],
    at_boundary: bool,
    mut update: impl FnMut(&mut Effects, Uuid) -> Vec<game::effects::combat::Change>,
) -> Result<()> {
    let characters: Vec<_> = participants
        .iter()
        .filter_map(|row| uid(row, "characterId"))
        .collect();
    let mut incapacitated = Vec::new();
    for mut sheet in sheets(
        tx,
        context.campaign,
        &characters,
        true,
        Some(context.encounter),
    )
    .await?
    {
        let Some(participant) = participants
            .iter_mut()
            .find(|row| uid(row, "characterId") == Some(sheet.character))
        else {
            continue;
        };
        let id = uid(participant, "id").ok_or_else(Problem::internal)?;
        let changes = update(&mut sheet.effects, id);
        if !changes.is_empty() {
            sheet
                .effects
                .on_ended(tx, context.campaign, sheet.character, &changes, at_boundary)
                .await?;
            sheet
                .persist(
                    tx,
                    context.campaign,
                    context.session,
                    context.actor,
                    context.command_id,
                    &changes,
                )
                .await?;
            if sheet.effects.breaks_concentration() {
                incapacitated.push(sheet.character);
            }
            advance_action_revision(participant)?;
        }
    }
    // A cascade can update other sheets already read by this boundary.
    // Apply it after the snapshots above have been persisted.
    if let Some(command) = context.command_id {
        for character in incapacitated {
            if let Some(id) = game::concentration::current(tx, context.campaign, character).await? {
                game::concentration::finish(
                    tx,
                    context.actor,
                    game::concentration::End {
                        campaign: context.campaign,
                        character,
                        id,
                        session: Some(context.session),
                        command,
                        reason: "incapacitated",
                        bump_caster: false,
                    },
                )
                .await?;
            }
        }
    }
    for participant in participants
        .iter_mut()
        .filter(|row| uid(row, "characterId").is_none())
    {
        let Some(records) = participant.get("ruleEffects") else {
            continue;
        };
        let mut effects = Effects::read(Some(records))?;
        let id = uid(participant, "id").ok_or_else(Problem::internal)?;
        let changes = update(&mut effects, id);
        if !changes.is_empty() {
            effects.on_ended_creature(
                &changes,
                &creature_consequence_duration(context, id, at_boundary),
            );
            participant["ruleEffects"] = effects.value();
            game::transformation::creature::reconcile(participant, false)?;
            advance_action_revision(participant)?;
            for change in changes {
                let mut detail = change.detail();
                detail["participantId"] = json!(id);
                detail["encounterId"] = json!(context.encounter);
                detail["_dmDetails"] = json!(true);
                game::record_event(
                    tx,
                    context.campaign,
                    context.actor,
                    game::GameEvent {
                        kind: "combat.effect.transition",
                        session_id: Some(context.session),
                        character_id: None,
                        command_id: context.command_id,
                        before: Value::Null,
                        after: detail,
                        disclosure: None,
                    },
                )
                .await?;
            }
        }
    }
    Ok(())
}

struct Mechanics {
    effects: Effects,
    tags: Tags,
    statistics: RuntimeStatistics,
    creature_profile: Option<creature_movement::Profile>,
    movement_speeds: Option<BTreeMap<creature_movement::Mode, creature_movement::Speed>>,
    sheet: Option<CombatRuntime>,
    surge: Option<Surge>,
    playable: bool,
    bonus_options: Vec<game::BonusActionOption>,
}

impl Mechanics {
    fn body_effects(subject: &Value, effects_field: &str) -> Result<Effects> {
        if !game::transformation::object::is_effective(subject) {
            return Effects::read(subject.get(effects_field));
        }
        let effect = &subject["transformation"]["effectId"];
        let attached = json!(
            subject[effects_field]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|row| row["id"] == *effect)
                .collect::<Vec<_>>()
        );
        Effects::read(Some(&attached))
    }

    async fn load(
        tx: &mut Tx<'_>,
        context: &Context<'_>,
        participant: &Value,
        write: bool,
    ) -> Result<Self> {
        if let Some(character) = uid(participant, "characterId") {
            let Some(sheet) =
                combat_runtime(tx, context.campaign, context.actor, character, write).await?
            else {
                return Ok(Self {
                    effects: Effects::read(None)?,
                    tags: Tags::default(),
                    statistics: RuntimeStatistics::default(),
                    creature_profile: None,
                    movement_speeds: None,
                    sheet: None,
                    surge: None,
                    playable: false,
                    bonus_options: Vec::new(),
                });
            };
            let effects = Self::body_effects(&sheet.state, "effects")?;
            let tags = effects.tags();
            let mut sheet = sheet;
            let statistics = std::mem::take(&mut sheet.statistics);
            let mut bonus_options = std::mem::take(&mut sheet.bonus_options);
            let playable = sheet.playable
                && !game::transformation::object::is_effective(&sheet.state)
                && sheet
                    .state
                    .pointer("/hitPoints/current")
                    .and_then(Value::as_u64)
                    .is_none_or(|hp| hp > 0);
            let (surge, class_bonus) =
                action_sources(tx, context.campaign, character, &sheet).await?;
            bonus_options.extend(class_bonus);
            let movement_speeds = if context.revised_movement {
                creature_movement::character_speeds(
                    &statistics,
                    sheet.movement_without_effects.unwrap_or_default(),
                )
            } else {
                None
            };
            return Ok(Self {
                effects,
                tags,
                statistics,
                creature_profile: None,
                movement_speeds,
                sheet: Some(sheet),
                surge,
                playable,
                bonus_options,
            });
        }
        let effects = Self::body_effects(participant, "ruleEffects")?;
        let tags = effects.tags();
        let object_form = game::transformation::object::is_effective(participant);
        let (statistics, creature_profile, movement_speeds) = if object_form {
            let statistics =
                Effects::read(None)?.statistics(number(participant, "armorClass"), [])?;
            (statistics, None, None)
        } else {
            let profile = creature_movement::Profile::read(participant);
            let statistics =
                effects.statistics(number(participant, "armorClass"), profile.statistics())?;
            let speeds = profile.speeds(&statistics);
            (statistics, Some(profile), Some(speeds))
        };
        let playable = super::suppression::present(participant)
            && !object_form
            && !is_dead(participant)
            && number(participant, "hp").is_none_or(|hp| hp > 0);
        let bonus_options = if playable {
            super::sidekick::bonus_options(tx, participant).await?
        } else {
            Vec::new()
        };
        Ok(Self {
            effects,
            tags,
            statistics,
            creature_profile,
            movement_speeds,
            sheet: None,
            surge: None,
            playable,
            bonus_options,
        })
    }

    fn window<'a>(&'a self, context: &Context<'_>, participant: &Value) -> Window<'a> {
        Window {
            running: context.running,
            own_turn: uid(participant, "id").is_some_and(|id| context.turn_members.contains(&id)),
            playable: self.playable,
            revised_movement: context.revised_movement,
            speed: self.stat("movement.walk").unwrap_or_default(),
            speed_without_effects: self.sheet.as_ref().map_or_else(
                || number(participant, "speedFeet").unwrap_or_default(),
                |sheet| sheet.movement_without_effects.unwrap_or_default() as u32,
            ),
            movement_speeds: self.movement_speeds.as_ref(),
            can_hover: self
                .creature_profile
                .as_ref()
                .is_some_and(creature_movement::Profile::can_hover),
            movement_has_notes: self.creature_profile.is_some()
                && creature_movement::table_notes(participant).next().is_some(),
            tags: &self.tags,
            surge: self.surge.as_ref(),
            bonus_options: &self.bonus_options,
        }
    }

    fn stat(&self, key: &str) -> Option<u32> {
        self.statistics
            .values
            .get(key)
            .map(|stat| stat.value as u32)
    }
}

async fn action_sources(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    sheet: &CombatRuntime,
) -> Result<(Option<Surge>, Vec<game::BonusActionOption>)> {
    let (feature, maximum, bonus) = game::combat_action_sources(
        tx,
        campaign,
        character,
        sheet.report.as_ref(),
        &sheet.references,
    )
    .await?;
    let surge = if let Some((source, restrict_magic)) = feature {
        Some(Surge {
            source,
            restrict_magic,
            maximum,
            used: game::action_surge_used(tx, character).await?,
        })
    } else {
        None
    };
    Ok((surge, bonus))
}

pub(super) async fn project(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: &Value,
    authorized_private: bool,
) -> Result<Value> {
    if !authorized_private {
        return Ok(json!({}));
    }
    let mechanics = Mechanics::load(tx, context, participant, false).await?;
    if uid(participant, "characterId").is_some() && mechanics.sheet.is_none() {
        return Ok(json!({}));
    }
    let mut fields = json!({"economy":Economy::read(participant)?.view(&mechanics.window(context, participant))});
    if context.actor.is_dm && super::help::creature_helper(participant) {
        fields["economy"]["helpSkills"] = json!(super::help::creature_skills(participant));
    }
    if uid(participant, "characterId").is_none()
        && let Some(effect) = game::transformation::bonus_exit(participant)?
    {
        fields["formExit"] = json!({"effectId":effect,
            "available":Economy::read(participant)?.bonus_available(&mechanics.window(context, participant))});
    }
    if context.actor.is_dm {
        let creature_sources;
        let references = if let Some(sheet) = &mechanics.sheet {
            sheet.references.as_slice()
        } else {
            creature_sources = mechanics
                .effects
                .creature_references(tx, context.campaign, context.actor.account_id)
                .await?;
            creature_sources.as_slice()
        };
        let projected = mechanics.effects.projection(references, true);
        fields["conditions"] = json!(
            projected
                .iter()
                .filter_map(|effect| effect["name"].as_str())
                .collect::<Vec<_>>()
        );
        fields["effects"] = json!(projected);
        fields["armorClass"] = json!(mechanics.stat("armor.class"));
        fields["speedFeet"] = json!(mechanics.stat("movement.walk"));
        if let (Some(profile), Some(speeds)) =
            (&mechanics.creature_profile, &mechanics.movement_speeds)
        {
            fields["creatureMovement"] =
                profile.view(speeds, participant, mechanics.tags.no_movement);
        }
        if let Some(sheet) = &mechanics.sheet {
            fields["sheetRevision"] = json!(sheet.revision);
            if let Ok(points) = game::effects::exhaustion::hit_points(&sheet.state) {
                fields["hp"] = json!(points.current);
                fields["maxHp"] = json!(points.maximum);
                fields["temporaryHp"] = json!(points.temporary);
            }
        } else if uid(participant, "characterId").is_none() {
            fields["hpRules"] = json!(health::rules(participant)?);
            fields["dead"] = json!(is_dead(participant));
            if context.running
                && !game::transformation::object::is_effective(participant)
                && !is_dead(participant)
                && super::suppression::present(participant)
            {
                let windows =
                    effect_saves::creature_windows(tx, context, participant, &mechanics.effects)
                        .await?;
                if !windows.is_empty() {
                    fields["effectSaves"] = json!(windows);
                }
            }
        }
    }
    Ok(fields)
}
