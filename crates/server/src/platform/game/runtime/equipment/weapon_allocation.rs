use grimoria_compendium::{
    builder::EntryRef,
    rules::{WeaponAllocationTrigger, WeaponBonusAllocation},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json as DbJson;
use uuid::Uuid;

use super::{attunement, mechanics};
use crate::platform::{
    Problem, Result,
    combat::AbilityCombat,
    equipment_errata::EquipmentRule,
    game::{self, GameActor, GameEvent, Tx, inventory},
};

pub(super) fn definition(item: &Value) -> Option<WeaponBonusAllocation> {
    let data = &item["mechanics"]["data"];
    if data["attunement"] != true
        || mechanics::kind(item) != Some("weapon")
        || !mechanics::base_data(item)["tags"]
            .as_array()?
            .iter()
            .any(|tag| tag == "m" || tag == "melee")
    {
        return None;
    }
    let rule: WeaponBonusAllocation = if let Some(raw) = data.get("weaponBonusAllocation") {
        serde_json::from_value(raw.clone()).ok()?
    } else if EquipmentRule::for_item(item) == Some(EquipmentRule::SwordOfKas) {
        WeaponBonusAllocation {
            version: 1,
            total: 3,
            trigger: WeaponAllocationTrigger::AttackAction,
        }
    } else {
        return None;
    };
    rule.validate().ok()?;
    Some(rule)
}

fn source(item: &Value) -> Option<(Uuid, EntryRef)> {
    let release = serde_json::from_value(item.pointer("/mechanics/releaseId")?.clone()).ok()?;
    let reference = serde_json::from_value(item.get("reference")?.clone()).ok()?;
    Some((release, reference))
}

#[derive(sqlx::FromRow)]
pub(super) struct Active {
    pub item_id: Uuid,
    encounter_id: Uuid,
    visit: i32,
    source_release_id: Uuid,
    source: DbJson<EntryRef>,
    total: i16,
    armor: i16,
    held_revision: Option<i32>,
    released_revision: Option<i32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum Holding {
    Held,
    Released,
    Unobserved,
}

impl Active {
    pub(super) fn matches(&self, item: &Value) -> bool {
        source(item).is_some_and(|(release, reference)| {
            release == self.source_release_id && reference == self.source.0
        }) && definition(item).is_some_and(|rule| i16::from(rule.total) == self.total)
    }

    pub(super) fn armor(&self) -> u8 {
        // The database enforces armor <= total <= 3.
        self.armor as u8
    }

    pub(super) fn held(&self, revision: i32) -> bool {
        self.held_revision == Some(revision)
    }

    pub(super) fn holding(&self, revision: i32) -> Holding {
        if self.held(revision) {
            Holding::Held
        } else if self.released_revision == Some(revision) {
            Holding::Released
        } else {
            Holding::Unobserved
        }
    }
}

pub(super) async fn active(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
) -> Result<Vec<Active>> {
    Ok(sqlx::query_as(
        "SELECT a.item_id,a.encounter_id,a.visit,a.source_release_id,a.source,a.total,a.armor,a.held_revision,a.released_revision
         FROM grimoria.weapon_bonus_allocations a
         JOIN grimoria.combat_encounters e ON (e.id,e.campaign_id)=(a.encounter_id,a.campaign_id)
         JOIN grimoria.game_sessions s ON (s.id,s.campaign_id)=(e.session_id,e.campaign_id)
         WHERE a.campaign_id=$1 AND a.character_id=$2 AND a.ended_at IS NULL
           AND e.ended_at IS NULL AND s.ended_at IS NULL",
    )
    .bind(campaign)
    .bind(character)
    .fetch_all(&mut **tx)
    .await?)
}

pub(in crate::platform) async fn active_item_holding(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    encounter: Uuid,
    item: &inventory::Item,
) -> Result<Holding> {
    let Some(character) = item
        .character_id
        .filter(|_| definition(&item.definition).is_some())
    else {
        return Ok(Holding::Unobserved);
    };
    Ok(active(tx, campaign, character)
        .await?
        .iter()
        .find(|allocation| {
            allocation.encounter_id == encounter
                && allocation.item_id == item.id
                && allocation.matches(&item.definition)
        })
        .map_or(Holding::Unobserved, |allocation| {
            allocation.holding(item.revision)
        }))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct AttackUse {
    item_id: Uuid,
    item_revision: i32,
    held: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    grip: Option<super::grip::Attestation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    armor: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attack_action: Option<AttackAction>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AttackAction {
    pool: ActionPool,
    recorded_action: Option<Uuid>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum ActionPool {
    Action,
    ActionSurge,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct AttackBonus {
    pub remaining: u8,
    pub damage: u8,
    armor: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::platform) grip: Option<super::grip::ResolvedGrip>,
}

pub(in crate::platform) async fn attack(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    character: Uuid,
    actor: &GameActor,
    usage: &AttackUse,
    command: Uuid,
) -> Result<AttackBonus> {
    if !actor.is_dm || !usage.held {
        return Err(Problem::bad(
            "Attesta l’uso e l’impugnatura dell’arma del tiro.",
        ));
    }
    let mut combat = AbilityCombat::read(tx, campaign, character, actor, true).await?;
    let own_visit = combat
        .as_ref()
        .and_then(|combat| combat.own_attack_visit(session));
    let (owner, state): (Uuid, Value) = sqlx::query_as(
        "SELECT account_id,state FROM grimoria.character_sheets WHERE (campaign_id,character_id)=($1,$2) FOR UPDATE",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?;
    let items = inventory::items(tx, campaign, character).await?;
    let item = items
        .iter()
        .find(|item| item.id == usage.item_id && item.quantity == 1)
        .ok_or_else(Problem::missing)?;
    let rule = definition(&item.definition)
        .ok_or_else(|| Problem::bad("Questa variante dell’arma non offre una ripartizione."))?;
    let (release, reference) = source(&item.definition).ok_or_else(Problem::missing)?;
    if !game::transformation::equipment_available(&state, Some(item.id))?
        || game::effects::suppression::item_suppressed(&state, item.id, &item.definition)?
    {
        return Err(Problem::conflict(
            "La proprietà magica dell’arma non è disponibile per questo tiro.",
        ));
    }
    if item.revision != usage.item_revision
        || item.runtime["equipped"] != true
        || item.runtime["attuned"] != true
        || !attunement::meets_stored_requirement(tx, campaign, actor, item).await?
    {
        return Err(Problem::conflict(
            "Aggiorna l’arma equipaggiata e in sintonia prima del tiro.",
        ));
    }
    let active = active(tx, campaign, character).await?;
    let grip = super::grip::require(
        item,
        &items,
        &state,
        &active,
        combat
            .as_ref()
            .is_some_and(|active| active.mounted(Some(session))),
        usage.grip,
    )?;
    let existing = active
        .into_iter()
        .find(|allocation| allocation.item_id == item.id);
    if existing
        .as_ref()
        .is_some_and(|allocation| !allocation.matches(&item.definition))
    {
        return Err(Problem::conflict(
            "La fonte dell’arma è cambiata durante il turno.",
        ));
    }

    let mut record = None;
    if let Some(action) = &usage.attack_action {
        if rule.trigger != WeaponAllocationTrigger::AttackAction {
            return Err(Problem::bad(
                "Questa ripartizione non è legata all’azione di Attacco.",
            ));
        }
        let visit = own_visit
            .ok_or_else(|| Problem::conflict("L’azione di Attacco richiede il turno attivo."))?;
        let armor = choice(rule, usage.armor)?;
        let pool = match action.pool {
            ActionPool::Action => "action",
            ActionPool::ActionSurge => "actionSurge",
        };
        combat
            .as_mut()
            .ok_or_else(Problem::internal)?
            .attack_action_payment(tx, campaign, actor, pool, action.recorded_action)
            .await?;
        record = Some((visit, armor));
    } else if rule.trigger == WeaponAllocationTrigger::FirstAttackOnOwnTurn
        && existing.is_none()
        && let Some(visit) = own_visit
    {
        record = Some((visit, choice(rule, usage.armor)?));
    }

    let (armor, changed) = if let Some(((encounter, visit, participant), armor)) = record {
        let saved = sqlx::query(
            "INSERT INTO grimoria.weapon_bonus_allocations AS a
             (campaign_id,encounter_id,visit,participant_id,character_id,item_id,source_release_id,source,total,armor,held_revision)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
             ON CONFLICT (encounter_id,visit,character_id,item_id)
             DO UPDATE SET armor=EXCLUDED.armor,held_revision=EXCLUDED.held_revision,released_revision=NULL
             WHERE $12 AND a.ended_at IS NULL AND (a.source_release_id,a.source,a.total)=
                 (EXCLUDED.source_release_id,EXCLUDED.source,EXCLUDED.total)",
        )
        .bind(campaign).bind(encounter).bind(visit).bind(participant)
        .bind(character).bind(item.id).bind(release).bind(DbJson(&reference))
        .bind(i16::from(rule.total)).bind(i16::from(armor))
        .bind(rule.requires_held().then_some(item.revision))
        .bind(rule.trigger == WeaponAllocationTrigger::AttackAction)
        .execute(&mut **tx).await?;
        if saved.rows_affected() != 1 {
            return Err(Problem::conflict("La ripartizione è cambiata."));
        }
        (armor, true)
    } else if let Some(allocation) = existing {
        if usage.armor.is_some() {
            return Err(Problem::conflict(
                "Scegli la ripartizione solo quando si apre la finestra dell’arma.",
            ));
        }
        let changed = rule.requires_held() && !allocation.held(item.revision);
        if changed {
            set_held(tx, campaign, character, &allocation, item.revision, true).await?;
        }
        (allocation.armor(), changed)
    } else {
        if usage.armor.is_some() {
            return Err(Problem::conflict(
                "L’attacco non apre la finestra di ripartizione di quest’arma.",
            ));
        }
        (0, false)
    };
    let remaining = rule.remaining(armor).ok_or_else(Problem::internal)?;
    let damage = rule.damage(armor).ok_or_else(Problem::internal)?;
    if changed {
        game::record_event(
            tx,
            campaign,
            actor,
            GameEvent {
                kind: "inventory.weapon_bonus_allocated",
                session_id: Some(session),
                character_id: Some(character),
                command_id: Some(command),
                before: Value::Null,
                after: json!({"itemId":item.id,"source":reference,"armor":armor,"weapon":remaining,
                "damage":damage,"held":true,"attackAction":usage.attack_action,"_dmDetails":true}),
                disclosure: None,
            },
        )
        .await?;
        notify(tx, campaign, owner).await?;
    }
    Ok(AttackBonus {
        remaining,
        damage,
        armor,
        grip,
    })
}

fn choice(rule: WeaponBonusAllocation, armor: Option<u8>) -> Result<u8> {
    armor
        .filter(|amount| rule.remaining(*amount).is_some())
        .ok_or_else(|| {
            Problem::bad("Scegli una ripartizione valida, anche di zero, per questo attacco.")
        })
}

async fn set_held(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    allocation: &Active,
    revision: i32,
    held: bool,
) -> Result<()> {
    let updated = sqlx::query(
        "UPDATE grimoria.weapon_bonus_allocations SET held_revision=$6,released_revision=$7
         WHERE (campaign_id,encounter_id,visit,character_id,item_id)=($1,$2,$3,$4,$5)
           AND ended_at IS NULL",
    )
    .bind(campaign)
    .bind(allocation.encounter_id)
    .bind(allocation.visit)
    .bind(character)
    .bind(allocation.item_id)
    .bind(held.then_some(revision))
    .bind((!held).then_some(revision))
    .execute(&mut **tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(Problem::conflict("La ripartizione è terminata."));
    }
    Ok(())
}

pub(super) async fn change_holding(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &inventory::Item,
    held: bool,
) -> Result<Option<bool>> {
    let character = item.character_id.ok_or_else(Problem::missing)?;
    if !definition(&item.definition).is_some_and(WeaponBonusAllocation::requires_held) {
        return Err(Problem::bad(
            "Lo stato di impugnatura non modifica questa ripartizione.",
        ));
    }
    let allocation = active(tx, campaign, character)
        .await?
        .into_iter()
        .find(|allocation| allocation.item_id == item.id && allocation.matches(&item.definition))
        .ok_or_else(|| Problem::conflict("La ripartizione è terminata."))?;
    if held
        && (item.runtime["equipped"] != true
            || item.runtime["attuned"] != true
            || !attunement::meets_stored_requirement(tx, campaign, actor, item).await?)
    {
        return Err(Problem::conflict(
            "Equipaggia l’arma in sintonia prima di attestarne l’impugnatura.",
        ));
    }
    let before = match allocation.holding(item.revision) {
        Holding::Held => Some(true),
        Holding::Released => Some(false),
        Holding::Unobserved => None,
    };
    if before == Some(held) {
        return Err(Problem::conflict("L’impugnatura è già quella indicata."));
    }
    set_held(tx, campaign, character, &allocation, item.revision, held).await?;
    Ok(before)
}

async fn notify(tx: &mut Tx<'_>, campaign: Uuid, owner: Uuid) -> Result<()> {
    game::changed_for_character(tx, campaign, owner, "inventory.changed").await?;
    game::changed_for_character(tx, campaign, owner, "character.sheet_changed").await
}

pub(in crate::platform) async fn expire(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    encounter: Uuid,
    participants: Option<&[Uuid]>,
) -> Result<()> {
    let owners: Vec<Uuid> = sqlx::query_scalar(
        "WITH expired AS (
           UPDATE grimoria.weapon_bonus_allocations SET ended_at=clock_timestamp()
           WHERE campaign_id=$1 AND encounter_id=$2 AND ended_at IS NULL
             AND ($3::uuid[] IS NULL OR participant_id=ANY($3))
           RETURNING character_id
         )
         SELECT DISTINCT c.account_id FROM expired a JOIN grimoria.characters c ON c.id=a.character_id",
    )
    .bind(campaign)
    .bind(encounter)
    .bind(participants)
    .fetch_all(&mut **tx)
    .await?;
    for owner in owners {
        notify(tx, campaign, owner).await?;
    }
    Ok(())
}
