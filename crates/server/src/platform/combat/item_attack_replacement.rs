use super::{creature_action_results, model::uid, *};
use crate::platform::{
    builder::storage::{CombatRuntime, combat_runtime},
    game::{
        equipment::{meets_stored_requirement, timed_items::shield_bash},
        inventory::{self, Item},
    },
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Replacement {
    participant_id: Uuid,
    target_id: Uuid,
    item_id: Uuid,
    item_revision: i32,
    attack_number: i32,
    pool: ActionPool,
    recorded_action_id: Option<Uuid>,
    distance_feet: u8,
    visible_target: bool,
    shield_held: bool,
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
    bludgeoning_total: u32,
    fire_total: u32,
}

#[derive(sqlx::FromRow)]
struct Pending {
    id: Uuid,
    source_participant_id: Uuid,
    target_participant_id: Uuid,
    target_character_id: Option<Uuid>,
    save_dc: i32,
    save_roll_id: Option<Uuid>,
}

fn save_dc(runtime: &CombatRuntime) -> Option<i32> {
    let stat = |key| {
        runtime
            .statistics
            .values
            .get(key)
            .map(|entry| entry.value)
            .filter(|value| value.is_finite() && value.fract() == 0.0)
            .map(|value| value as i32)
    };
    let dc = 8_i32
        .checked_add(stat("ability.str.modifier")?)?
        .checked_add(stat("proficiency.bonus")?)?;
    (1..=40).contains(&dc).then_some(dc)
}

async fn item_available(tx: &mut Tx<'_>, scope: &Scope<'_>, item: &Item) -> Result<bool> {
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

fn target_present(stored: &Stored, id: Uuid) -> Result<&Value> {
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
        || input.attack_number < 1
        || !input.visible_target
        || !input.shield_held
    {
        return Err(Problem::bad(
            "Attesta un attacco da sostituire, il bersaglio visibile e lo scudo impugnato.",
        ));
    }
    let context = stored.context(scope);
    if !context.running || !context.turn_members.contains(&input.participant_id) {
        return Err(Problem::conflict(
            "Il colpo di scudo richiede il turno effettivo del portatore.",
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
    let (effect, rule) = shield_bash(item, &runtime.state)?
        .ok_or_else(|| Problem::conflict("Il profilo attivo dell’esemplare è cambiato."))?;
    if !item_available(tx, scope, item).await? {
        return Err(Problem::missing());
    }
    if input.distance_feet > rule.range_feet {
        return Err(Problem::bad(
            "Il bersaglio è oltre la portata del colpo di scudo.",
        ));
    }
    let dc = save_dc(&runtime).ok_or_else(|| {
        Problem::conflict("Servono il modificatore di Forza e il bonus di competenza della scheda.")
    })?;
    let release = uid(&item.definition["mechanics"], "releaseId").ok_or_else(Problem::missing)?;
    let command = scope.cmd.ok_or_else(Problem::internal)?;
    let attack_action = input.recorded_action_id.unwrap_or(command);
    let id = Uuid::new_v4();
    let inserted = sqlx::query(
        "INSERT INTO grimoria.combat_item_attack_replacements
         (id,encounter_id,source_participant_id,source_character_id,target_participant_id,target_character_id,
          visit,attack_action_id,attack_number,item_id,item_revision,effect_id,source_release_id,item_reference,save_dc)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)
         ON CONFLICT (encounter_id,visit,source_character_id) DO NOTHING",
    )
    .bind(id).bind(stored.enc.id).bind(input.participant_id).bind(character)
    .bind(input.target_id).bind(target_character).bind(context.frontier).bind(attack_action)
    .bind(input.attack_number).bind(item.id).bind(item.revision).bind(effect)
    .bind(release).bind(&item.definition["reference"]).bind(dc)
    .execute(&mut **tx).await?;
    if inserted.rows_affected() != 1 {
        return Err(Problem::conflict(
            "Il colpo di scudo è già stato usato in questo turno.",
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
            "saving-throw.str",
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
        "attackActionId":attack_action,"attackNumber":input.attack_number,"targetId":input.target_id,
        "dc":dc,"rollId":roll,"_dmDetails":true}),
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
        "SELECT id,source_participant_id,target_participant_id,target_character_id,save_dc,save_roll_id
         FROM grimoria.combat_item_attack_replacements
         WHERE encounter_id=$1 AND id=$2 AND resolution IS NULL FOR UPDATE",
    )
    .bind(context.encounter).bind(input.replacement_id)
    .fetch_optional(&mut **tx).await?
    .ok_or_else(|| Problem::conflict("Il colpo di scudo non attende una risoluzione."))?;
    let target = target_present(stored, pending.target_participant_id)?;
    if uid(target, "characterId") != pending.target_character_id {
        return Err(Problem::missing());
    }
    let total = match (
        pending.target_character_id,
        pending.save_roll_id,
        input.physical_save_total,
    ) {
        (Some(character), Some(roll), None) => {
            narrative_rolls::answered_item_save_total(tx, scope.campaign, character, roll)
                .await?
                .ok_or_else(|| {
                    Problem::conflict("Il tiro salvezza fisico non è ancora registrato.")
                })?
        }
        (None, None, Some(total)) if (-1000..=1000).contains(&total) => total,
        _ => {
            return Err(Problem::bad(
                "Registra il tiro fisico dal canale previsto per il bersaglio.",
            ));
        }
    };
    let succeeded = total >= pending.save_dc;
    let (result_id, damage) = creature_action_results::shield_bash_damage(
        tx,
        &context,
        pending.source_participant_id,
        target,
        [input.bludgeoning_total, input.fire_total],
        succeeded,
    )
    .await?;
    let prone = if succeeded {
        None
    } else {
        let member = stored
            .enc
            .participants
            .iter_mut()
            .find(|row| uid(row, "id") == Some(pending.target_participant_id))
            .ok_or_else(Problem::missing)?;
        rules::apply_shield_bash_prone(tx, &context, member).await?
    };
    let result = json!({"replacementId":pending.id,"targetId":pending.target_participant_id,
        "dc":pending.save_dc,"total":total,"succeeded":succeeded,"damage":damage,"resultId":result_id,
        "proneEffectId":prone,"_dmDetails":true});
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
            let spent: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM grimoria.combat_item_attack_replacements
                 WHERE encounter_id=$1 AND visit=$2 AND source_character_id=$3)",
            )
            .bind(context.encounter)
            .bind(context.frontier)
            .bind(character)
            .fetch_one(&mut **tx)
            .await?;
            if spent {
                continue;
            }
            let mut items = inventory::items(tx, scope.campaign, character).await?;
            items.retain(|item| {
                item.definition
                    .pointer("/mechanics/data/timedItemEffect/shieldBash")
                    .is_some()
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
            let Some(dc) = save_dc(&runtime) else {
                continue;
            };
            let payments = rules::attack_replacement_payments(tx, &context, member).await?;
            if payments.is_empty() {
                continue;
            }
            for item in &items {
                if let Some((_, bash)) = shield_bash(item, &runtime.state)?
                    && item_available(tx, scope, item).await?
                {
                    let projected =
                        inventory::view_item(tx, scope.campaign, scope.actor, item).await?;
                    available.push(json!({"participantId":participant,"itemId":item.id,
                        "itemRevision":item.revision,"name":projected["name"],"rangeFeet":bash.range_feet,
                        "dc":dc,"payments":payments}));
                }
            }
        }
    }
    let pending: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',r.id,'participantId',r.source_participant_id,
                'targetId',r.target_participant_id,'attackNumber',r.attack_number,'dc',r.save_dc,
                'rollId',r.save_roll_id,'recordPhysicalSave',r.target_character_id IS NULL,
                'saveRecorded', EXISTS(SELECT 1 FROM grimoria.narrative_roll_targets n
                  WHERE n.roll_id=r.save_roll_id AND n.character_id=r.target_character_id AND n.status='answered'))
         FROM grimoria.combat_item_attack_replacements r
         WHERE r.encounter_id=$1 AND r.resolution IS NULL ORDER BY r.visit,r.id",
    )
    .bind(context.encounter)
    .fetch_all(&mut **tx)
    .await?;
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
