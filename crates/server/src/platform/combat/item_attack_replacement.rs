use super::{creature_action_results, model::uid, *};
use crate::platform::narrative_rolls::CombatSaveDecision;
use crate::platform::{
    builder::storage::{CombatRuntime, combat_runtime},
    game::{
        equipment::{meets_stored_requirement, timed_items::attack_replacement},
        inventory::{self, Item},
    },
};
use grimoria_compendium::{
    builder::Ability,
    rules::timed_items::{AttackReplacement, Presence},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Replacement {
    participant_id: Uuid,
    target_id: Uuid,
    item_id: Uuid,
    item_revision: i32,
    attack_number: i32,
    attested_attack_count: i32,
    pool: ActionPool,
    recorded_action_id: Option<Uuid>,
    distance_feet: u16,
    visible_target: bool,
    presence: Presence,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ActionPool {
    Action,
    ActionSurge,
}

impl ActionPool {
    fn key(&self) -> &'static str {
        match self {
            Self::Action => "action",
            Self::ActionSurge => "actionSurge",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resolution {
    replacement_id: Uuid,
    physical_save_total: Option<i32>,
    expected_physical_dice: Option<String>,
    expected_mode: Option<physical_save_dice::Mode>,
    damage_totals: Vec<u32>,
}

#[derive(sqlx::FromRow)]
struct Pending {
    id: Uuid,
    source_participant_id: Uuid,
    target_participant_id: Uuid,
    target_character_id: Option<Uuid>,
    save_dc: i32,
    save_roll_id: Option<Uuid>,
    profile: DbJson<AttackReplacement>,
}

fn save_dc(runtime: &CombatRuntime, ability: Ability) -> Option<i32> {
    let stat = |key: &str| {
        runtime
            .statistics
            .values
            .get(key)
            .map(|entry| entry.value)
            .filter(|value| value.is_finite() && value.fract() == 0.0)
            .map(|value| value as i32)
    };
    let dc = 8_i32
        .checked_add(stat(&format!("ability.{}.modifier", ability.key()))?)?
        .checked_add(stat("proficiency.bonus")?)?;
    (1..=40).contains(&dc).then_some(dc)
}

pub(super) async fn item_available(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    item: &Item,
) -> Result<bool> {
    Ok(
        inventory::definition_visible(tx, scope.campaign, scope.actor, item).await?
            && inventory::has_property_access(
                tx,
                scope.campaign,
                scope.actor,
                item,
                inventory::Field::Mechanics,
            )
            .await?
            && meets_stored_requirement(tx, scope.campaign, scope.actor, item).await?,
    )
}

pub(super) fn target_present(stored: &Stored, id: Uuid) -> Result<&Value> {
    let target = stored.enc.participant(id)?;
    if !suppression::present(target) || target["dead"] == true {
        return Err(Problem::conflict(
            "Il bersaglio non è presente nell’incontro.",
        ));
    }
    Ok(target)
}

pub(super) async fn prepare(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    payload: Value,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let input: Replacement = serde_json::from_value(payload)
        .map_err(|_| Problem::bad("Controlla i dati dell’attacco sostituito."))?;
    if input.participant_id == input.target_id
        || !(1..=input.attested_attack_count).contains(&input.attack_number)
        || !input.visible_target
    {
        return Err(Problem::bad(
            "Attesta il bersaglio visibile e indica quale degli attacchi ammessi sostituire.",
        ));
    }
    let context = stored.context(scope);
    if !context.running || !context.turn_members.contains(&input.participant_id) {
        return Err(Problem::conflict(
            "La sostituzione richiede il turno effettivo del portatore.",
        ));
    }
    let character = uid(target_present(stored, input.participant_id)?, "characterId")
        .ok_or_else(Problem::missing)?;
    let target_character = uid(target_present(stored, input.target_id)?, "characterId");
    let Some(runtime) = combat_runtime(tx, scope.campaign, scope.actor, character, true)
        .await?
        .filter(|runtime| runtime.playable)
    else {
        return Err(Problem::missing());
    };
    let items = inventory::items(tx, scope.campaign, character).await?;
    let item = items
        .iter()
        .find(|item| item.id == input.item_id)
        .filter(|item| item.revision == input.item_revision)
        .ok_or_else(Problem::missing)?;
    let (effect, presence, rule) = attack_replacement(item, &runtime.state)?
        .ok_or_else(|| Problem::conflict("Il profilo attivo dell’esemplare è cambiato."))?;
    if !item_available(tx, scope, item).await? {
        return Err(Problem::missing());
    }
    if input.presence != presence || input.distance_feet > rule.range_feet {
        return Err(Problem::bad(
            "Controlla la posizione dell’oggetto e la portata del bersaglio.",
        ));
    }
    let dc = save_dc(&runtime, rule.dc_ability).ok_or_else(|| {
        Problem::conflict(
            "La scheda deve indicare il modificatore previsto e il bonus di competenza.",
        )
    })?;
    let release = uid(&item.definition["mechanics"], "releaseId").ok_or_else(Problem::missing)?;
    let command = scope.cmd.ok_or_else(Problem::internal)?;
    let attack_action = input.recorded_action_id.unwrap_or(command);
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO grimoria.combat_item_attack_replacements
         (id,encounter_id,source_participant_id,source_character_id,target_participant_id,target_character_id,
          visit,attack_action_id,attack_number,attested_attack_count,item_id,item_revision,effect_id,
          source_release_id,item_reference,profile,save_dc)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)
         ON CONFLICT DO NOTHING",
    )
    .bind(id).bind(stored.enc.id).bind(input.participant_id).bind(character)
    .bind(input.target_id).bind(target_character).bind(context.frontier).bind(attack_action)
    .bind(input.attack_number).bind(input.attested_attack_count).bind(item.id).bind(item.revision).bind(effect)
    .bind(release).bind(&item.definition["reference"]).bind(DbJson(&rule)).bind(dc)
    .execute(&mut **tx).await?;
    if inserted.rows_affected() != 1 {
        return Err(Problem::conflict(
            "L’attacco è già stato sostituito o questa proprietà è già stata usata nel turno.",
        ));
    }
    let participant = stored
        .enc
        .participants
        .iter_mut()
        .find(|row| uid(row, "id") == Some(input.participant_id))
        .ok_or_else(Problem::missing)?;
    rules::payment(
        tx,
        &context,
        participant,
        input.pool.key(),
        input.recorded_action_id,
        true,
        rules::PaymentPurpose::Attack,
    )
    .await?;
    let roll = if let Some(target) = target_character {
        let roll = narrative_rolls::request_item_save(
            tx,
            scope.campaign,
            scope.actor,
            target,
            &format!("saving-throw.{}", rule.save_ability.key()),
            dc,
        )
        .await?;
        sqlx::query(
            "UPDATE grimoria.combat_item_attack_replacements SET save_roll_id=$2 WHERE id=$1",
        )
        .bind(id)
        .bind(roll)
        .execute(&mut **tx)
        .await?;
        Some(roll)
    } else {
        None
    };
    Ok(
        json!({"replacementId":id,"itemId":item.id,"effectId":effect,
        "attackActionId":attack_action,"attackNumber":input.attack_number,"attestedAttackCount":input.attested_attack_count,
        "targetId":input.target_id,"dc":dc,"saveAbility":rule.save_ability,"rollId":roll,"_dmDetails":true}),
    )
}

pub(super) async fn resolve(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    payload: Value,
) -> Result<Value> {
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let input: Resolution = serde_json::from_value(payload)
        .map_err(|_| Problem::bad("Controlla i risultati dei dadi fisici."))?;
    let context = stored.context(scope);
    let pending: Pending = sqlx::query_as(
        "SELECT id,source_participant_id,target_participant_id,target_character_id,save_dc,save_roll_id,profile
         FROM grimoria.combat_item_attack_replacements
         WHERE encounter_id=$1 AND id=$2 AND resolution IS NULL FOR UPDATE",
    )
    .bind(context.encounter).bind(input.replacement_id)
    .fetch_optional(&mut **tx).await?
    .ok_or_else(|| Problem::conflict("L’attacco sostitutivo non attende una risoluzione."))?;
    let target = target_present(stored, pending.target_participant_id)?;
    if uid(target, "characterId") != pending.target_character_id {
        return Err(Problem::missing());
    }
    let (total, receipt, automatic_roll) = match (
        pending.target_character_id,
        pending.save_roll_id,
        input.physical_save_total,
    ) {
        (Some(character), Some(roll), None)
            if input.expected_physical_dice.is_none() && input.expected_mode.is_none() =>
        {
            let recorded = narrative_rolls::answered_combat_save(
                tx,
                scope.campaign,
                context.session,
                character,
                roll,
            )
            .await?
            .ok_or_else(|| Problem::conflict("Il tiro salvezza fisico non è ancora registrato."))?;
            match recorded {
                CombatSaveDecision::AutomaticFailure { roll_id } => (None, None, Some(roll_id)),
                CombatSaveDecision::Rolled(roll) => (Some(roll.total), Some(json!(roll)), None),
            }
        }
        (None, None, total) if total.is_none_or(|value| (-1000..=1000).contains(&value)) => {
            let receipt = physical_save_dice::confirm(
                tx,
                &mut stored.enc.participants,
                physical_save_dice::Subject {
                    context: &context,
                    participant: pending.target_participant_id,
                    ability: pending.profile.0.save_ability,
                    origin: physical_save_dice::Origin::Replacement(pending.id),
                },
                physical_save_dice::Attestation {
                    total,
                    expected_token: input.expected_physical_dice.as_deref(),
                    expected_mode: input.expected_mode,
                },
            )
            .await?;
            let total = receipt.as_ref().map(|rolled| rolled.total);
            (total, receipt.map(|receipt| json!(receipt)), None)
        }
        _ => {
            return Err(Problem::bad(
                "Registra il tiro fisico dal canale previsto per il bersaglio.",
            ));
        }
    };
    let target = target_present(stored, pending.target_participant_id)?;
    let succeeded = total.is_some_and(|total| total >= pending.save_dc);
    let (result_id, damage) = creature_action_results::replacement_damage(
        tx,
        &context,
        pending.source_participant_id,
        target,
        &pending.profile.0,
        &input.damage_totals,
        succeeded,
    )
    .await?;
    let condition_effect =
        if let Some(condition) = pending.profile.0.failed_condition.filter(|_| !succeeded) {
            let member = stored
                .enc
                .participants
                .iter_mut()
                .find(|row| uid(row, "id") == Some(pending.target_participant_id))
                .ok_or_else(Problem::missing)?;
            rules::apply_item_replacement_condition(tx, &context, member, condition).await?
        } else {
            None
        };
    let mut result = json!({"replacementId":pending.id,"targetId":pending.target_participant_id,
        "dc":pending.save_dc,"total":total,"succeeded":succeeded,"damage":damage,"resultId":result_id,
        "conditionEffectId":condition_effect,"_dmDetails":true});
    if let Some(receipt) = receipt {
        result["savingThrow"] = receipt;
    } else {
        result["automaticFailure"] = json!(true);
        if let Some(roll_id) = automatic_roll {
            result["saveDecision"] = json!({"rollId":roll_id,"kind":"automaticFailure"});
        }
    }
    sqlx::query("UPDATE grimoria.combat_item_attack_replacements SET resolution=$2 WHERE id=$1")
        .bind(pending.id)
        .bind(&result)
        .execute(&mut **tx)
        .await?;
    Ok(result)
}

pub(super) async fn projection(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &Stored,
) -> Result<Value> {
    let context = stored.context(scope);
    let mut available = Vec::new();
    if context.running {
        for participant in &context.turn_members {
            let member = stored.enc.participant(*participant)?;
            let Some(character) = uid(member, "characterId") else {
                continue;
            };
            let mut items = inventory::items(tx, scope.campaign, character).await?;
            items.retain(|item| {
                item.definition
                    .pointer("/mechanics/data/timedItemEffect/attackReplacement")
                    .is_some()
            });
            if items.is_empty() {
                continue;
            }
            let spent: Vec<String> = sqlx::query_scalar(
                "SELECT item_reference->>'entryId' FROM grimoria.combat_item_attack_replacements
                 WHERE encounter_id=$1 AND visit=$2 AND source_character_id=$3",
            )
            .bind(context.encounter)
            .bind(context.frontier)
            .bind(character)
            .fetch_all(&mut **tx)
            .await?;
            items.retain(|item| {
                item.definition
                    .pointer("/reference/entryId")
                    .and_then(Value::as_str)
                    .is_some_and(|entry| !spent.iter().any(|id| id == entry))
            });
            if items.is_empty() {
                continue;
            }
            let Some(runtime) = combat_runtime(tx, scope.campaign, scope.actor, character, false)
                .await?
                .filter(|runtime| runtime.playable)
            else {
                continue;
            };
            let payments = rules::attack_replacement_payments(tx, &context, member).await?;
            if payments.is_empty() {
                continue;
            }
            for item in &items {
                if let Some((_, presence, rule)) = attack_replacement(item, &runtime.state)?
                    && let Some(dc) = save_dc(&runtime, rule.dc_ability)
                    && item_available(tx, scope, item).await?
                {
                    let projected =
                        inventory::view_item(tx, scope.campaign, scope.actor, item).await?;
                    available.push(json!({"participantId":participant,"itemId":item.id,
                        "itemRevision":item.revision,"name":projected["name"],"rangeFeet":rule.range_feet,
                        "presence":presence,"dc":dc,"saveAbility":rule.save_ability,"payments":payments}));
                }
            }
        }
    }
    let mut pending: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',r.id,'participantId',r.source_participant_id,
                'targetId',r.target_participant_id,'attackNumber',r.attack_number,'attestedAttackCount',r.attested_attack_count,
                'dc',r.save_dc,'saveAbility',r.profile->'saveAbility','successDamage',r.profile->'successDamage','damage',r.profile->'damage',
                'rollId',r.save_roll_id,'recordPhysicalSave',r.target_character_id IS NULL,
                'recordedSaveSucceeded', NULL::boolean)
         FROM grimoria.combat_item_attack_replacements r
         WHERE r.encounter_id=$1 AND r.resolution IS NULL ORDER BY r.visit,r.id",
    )
    .bind(context.encounter)
    .fetch_all(&mut **tx)
    .await?;
    for row in &mut pending {
        let (Some(id), Some(target)) = (uid(row, "id"), uid(row, "targetId")) else {
            continue;
        };
        let Ok(member) = target_present(stored, target) else {
            continue;
        };
        if let (Some(character), Some(roll)) = (uid(member, "characterId"), uid(row, "rollId")) {
            match narrative_rolls::answered_combat_save(
                tx,
                scope.campaign,
                context.session,
                character,
                roll,
            )
            .await?
            {
                Some(CombatSaveDecision::AutomaticFailure { .. }) => {
                    row["recordedSaveSucceeded"] = json!(false);
                    row["recordedAutomaticFailure"] = json!(true);
                }
                Some(CombatSaveDecision::Rolled(result)) => {
                    let dc = row["dc"].as_i64().ok_or_else(Problem::internal)?;
                    row["recordedSaveSucceeded"] = json!(i64::from(result.total) >= dc);
                }
                None => {}
            }
            continue;
        }
        if row["recordPhysicalSave"] != true {
            continue;
        }
        let ability: Ability =
            serde_json::from_value(row["saveAbility"].clone()).map_err(|_| Problem::internal())?;
        let offer = physical_save_dice::projection(
            tx,
            member,
            physical_save_dice::Subject {
                context: &context,
                participant: target,
                ability,
                origin: physical_save_dice::Origin::Replacement(id),
            },
        )
        .await?;
        row["physicalSaveOffer"] = json!(offer);
    }
    Ok(json!({"available":available,"pending":pending}))
}

pub(super) async fn retire(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    encounter: Uuid,
    participant: Option<Uuid>,
) -> Result<()> {
    let rolls: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "WITH retired AS (
           UPDATE grimoria.combat_item_attack_replacements
           SET resolution = jsonb_build_object('cancelled', true)
           WHERE encounter_id=$1 AND resolution IS NULL
             AND ($2::uuid IS NULL OR source_participant_id=$2 OR target_participant_id=$2)
           RETURNING save_roll_id, target_character_id
         )
         SELECT r.save_roll_id,r.target_character_id,c.account_id
         FROM retired r JOIN grimoria.characters c ON c.id=r.target_character_id
         WHERE r.save_roll_id IS NOT NULL",
    )
    .bind(encounter)
    .bind(participant)
    .fetch_all(&mut **tx)
    .await?;
    for (roll, character, owner) in rolls {
        narrative_rolls::retire_run_rolls(tx, campaign, owner, character, &[roll]).await?;
    }
    Ok(())
}
