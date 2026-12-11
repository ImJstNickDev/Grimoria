use grimoria_compendium::{builder::EntryRef, rules::WeaponBonusAllocation};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json as DbJson;
use uuid::Uuid;

use super::{attunement, mechanics};
use crate::platform::{
    Problem, Result,
    combat::AbilityCombat,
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
    let rule: WeaponBonusAllocation =
        serde_json::from_value(data.get("weaponBonusAllocation")?.clone()).ok()?;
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
}

pub(super) async fn active(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
) -> Result<Vec<Active>> {
    Ok(sqlx::query_as(
        "SELECT a.item_id,a.encounter_id,a.visit,a.source_release_id,a.source,a.total,a.armor,a.held_revision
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

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform) struct AttackUse {
    item_id: Uuid,
    item_revision: i32,
    held: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    armor: Option<u8>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct AttackBonus {
    pub remaining: u8,
    armor: u8,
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
    let combat = AbilityCombat::read(tx, campaign, character, actor, true).await?;
    let own_visit = combat.and_then(|combat| combat.own_attack_visit(session));
    let owner: Uuid = sqlx::query_scalar(
        "SELECT account_id FROM grimoria.character_sheets WHERE (campaign_id,character_id)=($1,$2) FOR UPDATE",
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
    if item.revision != usage.item_revision
        || item.runtime["equipped"] != true
        || item.runtime["attuned"] != true
        || !attunement::meets_stored_requirement(tx, campaign, actor, item).await?
    {
        return Err(Problem::conflict(
            "Aggiorna l’arma equipaggiata e in sintonia prima del tiro.",
        ));
    }
    let existing = active(tx, campaign, character)
        .await?
        .into_iter()
        .find(|allocation| allocation.item_id == item.id);
    let (armor, changed) = if let Some(allocation) = existing {
        if usage.armor.is_some() {
            return Err(Problem::conflict(
                "La scelta dell’arma è già stata registrata per il turno.",
            ));
        }
        if !allocation.matches(&item.definition) {
            return Err(Problem::conflict(
                "La fonte dell’arma è cambiata durante il turno.",
            ));
        }
        let changed = !allocation.held(item.revision);
        if changed {
            set_held(tx, campaign, character, &allocation, Some(item.revision)).await?;
        }
        (allocation.armor(), changed)
    } else if let Some((encounter, visit, participant)) = own_visit {
        let armor = usage
            .armor
            .filter(|amount| rule.remaining(*amount).is_some())
            .ok_or_else(|| {
                Problem::bad("Scegli una ripartizione valida, anche di zero, per il primo attacco.")
            })?;
        sqlx::query(
            "INSERT INTO grimoria.weapon_bonus_allocations
             (campaign_id,encounter_id,visit,participant_id,character_id,item_id,source_release_id,source,total,armor,held_revision)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        )
        .bind(campaign).bind(encounter).bind(visit).bind(participant)
        .bind(character).bind(item.id).bind(release).bind(DbJson(&reference))
        .bind(i16::from(rule.total)).bind(i16::from(armor)).bind(item.revision)
        .execute(&mut **tx)
        .await?;
        (armor, true)
    } else {
        if usage.armor.is_some() {
            return Err(Problem::conflict(
                "La ripartizione richiede il primo attacco del proprio turno attivo.",
            ));
        }
        (0, false)
    };
    let remaining = rule.remaining(armor).ok_or_else(Problem::internal)?;
    if changed {
        game::record_event(tx, campaign, actor, GameEvent {
            kind: "inventory.weapon_bonus_allocated",
            session_id: Some(session),
            character_id: Some(character),
            command_id: Some(command),
            before: Value::Null,
            after: json!({"itemId":item.id,"source":reference,"armor":armor,"weapon":remaining,"held":true,"_dmDetails":true}),
            disclosure: None,
        }).await?;
        notify(tx, campaign, owner).await?;
    }
    Ok(AttackBonus { remaining, armor })
}

async fn set_held(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    allocation: &Active,
    revision: Option<i32>,
) -> Result<()> {
    let updated = sqlx::query(
        "UPDATE grimoria.weapon_bonus_allocations SET held_revision=$6
         WHERE (campaign_id,encounter_id,visit,character_id,item_id)=($1,$2,$3,$4,$5)
           AND ended_at IS NULL",
    )
    .bind(campaign)
    .bind(allocation.encounter_id)
    .bind(allocation.visit)
    .bind(character)
    .bind(allocation.item_id)
    .bind(revision)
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
) -> Result<bool> {
    let character = item.character_id.ok_or_else(Problem::missing)?;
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
    let before = allocation.held(item.revision);
    if before == held {
        return Err(Problem::conflict("L’impugnatura è già quella indicata."));
    }
    set_held(
        tx,
        campaign,
        character,
        &allocation,
        held.then_some(item.revision),
    )
    .await?;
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
