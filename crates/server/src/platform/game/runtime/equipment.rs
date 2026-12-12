//! Inventory rules used by character projections, resource commands and rests.

use grimoria_compendium::builder::EntryRef;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::platform::{Problem, Result, game::Tx};

mod actions;
pub(in crate::platform) mod attack_redirection;
pub(super) mod attunement;
mod charges;
pub(in crate::platform) mod damage_defense;
mod depletion;
pub(in crate::platform) mod grip;
pub(super) mod mechanics;
mod seed;
pub(super) mod spellbooks;
pub(in crate::platform::game) use spellbooks::recording as spellbook_recording;
pub(super) mod styles;
#[cfg(test)]
mod tests;
pub(in crate::platform) mod timed_items;
pub(in crate::platform) mod weapon_allocation;

pub(in crate::platform::game) use actions::{Operation, apply, item_views};
pub(in crate::platform::game) use attunement::attunement_view;
pub(super) use charges::{
    apply_balance, inventory_pools, legacy_pool_state, pools_from, recharge_at_rest,
    require_item_charge_use, spend_presence_met,
};
pub(in crate::platform) use mechanics::combat_items;
pub(in crate::platform) use mechanics::{
    CombatItem, apply_attack_defense, apply_statistics, bonus_action_options, effective_build,
};
pub(in crate::platform::game) use seed::catalog_mechanics;
pub(in crate::platform) use seed::{migrate_seeded, seed};

pub(in crate::platform::game) fn initial_runtime(definition: &Value) -> Result<Value> {
    let mut runtime = json!({"equipped":false,"attuned":false});
    if let Some(maximum) = charge_rule(definition)
        .get("maximum")
        .and_then(Value::as_u64)
    {
        let maximum = u32::try_from(maximum)
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(Problem::internal)?;
        runtime["charges"] = json!({"current":maximum,"maximum":maximum});
    }
    Ok(runtime)
}

fn seed_runtime(
    definition: &Value,
    state: &Value,
    item_id: Option<Uuid>,
    equipped: bool,
) -> Result<Value> {
    let mut runtime = initial_runtime(definition)?;
    runtime["equipped"] = json!(equipped);
    if let Some(item_id) = item_id
        && let Some(previous) = super::resources::rows(&state["resources"])
            .find(|row| row["itemChargeFor"] == item_id.to_string())
    {
        let (current, maximum) = previous["current"]
            .as_u64()
            .zip(previous["maximum"].as_u64())
            .ok_or_else(Problem::internal)?;
        if current > maximum || maximum > u64::from(u32::MAX) {
            return Err(Problem::internal());
        }
        runtime["charges"] = json!({"current":current,"maximum":maximum});
    }
    Ok(runtime)
}

#[derive(Clone, Copy, Serialize)]
pub(super) struct HealingRoll {
    count: u32,
    sides: u32,
    bonus: u32,
}

impl HealingRoll {
    fn validate(self, total: u32) -> Result<u32> {
        if (self.count + self.bonus..=self.count * self.sides + self.bonus).contains(&total) {
            Ok(total)
        } else {
            Err(Problem::bad(
                "Il totale del tiro fisico non rientra nell’intervallo della formula.",
            ))
        }
    }
}

fn healing_formula(definition: &Value) -> Option<HealingRoll> {
    let r: EntryRef = serde_json::from_value(definition.get("reference")?.clone()).ok()?;
    let (count, sides, bonus) = match (r.pack_id.as_str(), r.legacy_revision(), r.entry_id.as_str())
    {
        ("official.dmg", Some(3), "magic-item.dmg.potion-of-healing") => (2, 4, 2),
        ("official.dmg", Some(3), "magic-item.dmg.potion-of-greater-healing") => (4, 4, 4),
        ("official.dmg", Some(3), "magic-item.dmg.potion-of-superior-healing") => (8, 4, 8),
        ("official.dmg", Some(3), "magic-item.dmg.potion-of-supreme-healing") => (10, 4, 20),
        _ => return None,
    };
    Some(HealingRoll {
        count,
        sides,
        bonus,
    })
}

pub(in crate::platform) fn attunement_required(definition: &Value) -> bool {
    let data = &definition["mechanics"]["data"];
    data["attunement"] == true
        || data["attunementRequirement"].is_string()
        || !data["attunementGate"].is_null()
}

pub(in crate::platform::game) fn requires_instance(definition: &Value, runtime: &Value) -> bool {
    attunement_required(definition)
        || !runtime["charges"].is_null()
        || definition.pointer("/mechanics/data/summon").is_some()
        || definition
            .pointer("/mechanics/data/boundCreatureCall")
            .is_some()
        || definition
            .pointer("/mechanics/data/timedItemEffect")
            .is_some()
        || definition.get("depletionOrigin").is_some()
}

pub(in crate::platform) use attunement::meets_stored_requirement;

async fn save_runtime(tx: &mut Tx<'_>, campaign: Uuid, item: Uuid, runtime: &Value) -> Result<()> {
    sqlx::query("UPDATE grimoria.inventory_items SET runtime=$3, revision=revision+1 WHERE campaign_id=$1 AND id=$2")
        .bind(campaign).bind(item).bind(runtime).execute(&mut **tx).await?;
    Ok(())
}

fn is_pearl(definition: &Value) -> bool {
    super::resources::read_reference(&definition["reference"]).is_some_and(|r| {
        r.pack_id == "official.dmg"
            && r.entry_id == "magic-item.dmg.pearl-of-power"
            && r.legacy_revision() == Some(3)
    })
}

fn charge_rule(definition: &Value) -> Value {
    if is_pearl(definition) {
        json!({"maximum":1,"recharge":"dawn"})
    } else {
        definition["mechanics"]["data"]["charges"].clone()
    }
}

pub(in crate::platform::game) fn validate_custom_mechanics(mechanics: &Value) -> Result<()> {
    let bad = || Problem::bad("Controlla la categoria e i dati meccanici dell’oggetto.");
    let map = mechanics.as_object().ok_or_else(bad)?;
    let kind = map.get("kind").and_then(Value::as_str).ok_or_else(bad)?;
    let data = map.get("data").ok_or_else(bad)?;
    if map.len() != 2
        || !matches!(
            kind,
            "item" | "equipment" | "weapon" | "armor" | "shield" | "magic-item"
        )
        || !grimoria_compendium::semantic::valid_unpacked_memberships(kind, data)
        || !grimoria_compendium::domain_schema::validate_data(kind, data, "/mechanics/data")
            .is_empty()
        || data.pointer("/charges/lastUse/replacement").is_some()
        || data.get("weaponProfile").is_some()
        || data.get("variantSelection").is_some()
        || data.get("timedItemEffect").is_some()
        || data.get("boundCreatureCall").is_some()
        || data["charges"]["maximum"]
            .as_u64()
            .is_some_and(|value| value > u64::from(u32::MAX))
    {
        return Err(bad());
    }
    Ok(())
}

#[derive(Default)]
pub(in crate::platform) struct SheetItems {
    owned: Vec<super::super::inventory::Item>,
    seeded: std::collections::BTreeSet<Uuid>,
}

pub(in crate::platform) async fn sheet_items(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
) -> Result<SheetItems> {
    let owned = super::super::inventory::items(tx, campaign, character).await?;
    let seeded = seed::seeded_ids(tx, character).await?;
    Ok(SheetItems { owned, seeded })
}

impl SheetItems {
    pub(super) fn owned(&self) -> &[super::super::inventory::Item] {
        &self.owned
    }
    pub(super) fn legacy_state(&self, character: Uuid, state: &Value) -> Value {
        charges::without_seeded_items(character, state, &self.seeded)
    }
}

/// The Builder retains its original grants for provenance. Active sheet views
/// recover the current inventory state without restoring spent or moved rows.
pub(in crate::platform) async fn project_sheet_items(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &super::super::GameActor,
    character: Uuid,
    state: &mut Value,
) -> Result<()> {
    let inventory = sheet_items(tx, campaign, character).await?;
    project_owned_items(tx, campaign, actor, character, state, &inventory).await
}

pub(in crate::platform) async fn project_owned_items(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &super::super::GameActor,
    character: Uuid,
    state: &mut Value,
    inventory: &SheetItems,
) -> Result<()> {
    if let Some(preparations) = state
        .get_mut("restPreparedSpells")
        .and_then(Value::as_array_mut)
    {
        for preparation in preparations.iter_mut().filter_map(Value::as_object_mut) {
            preparation.remove("itemSources");
        }
    }
    if inventory.owned.is_empty() && inventory.seeded.is_empty() {
        return Ok(());
    }
    let legacy = inventory.legacy_state(character, state);
    let mut items: Vec<_> = super::resources::rows(&legacy["items"]).cloned().collect();
    let original: std::collections::BTreeMap<_, _> = super::resources::rows(&state["items"])
        .enumerate()
        .map(|(index, row)| (seed::legacy_id(character, index, row), row))
        .collect();
    for item in &inventory.owned {
        let public = super::super::inventory::view_item(tx, campaign, actor, item).await?;
        // Publishing a possession in the private Compendium preserves the
        // owner's visible item. Only include its pin when the projection grants it.
        if item.definition["publishedFromPossession"] != true
            && item.definition.get("reference").is_some()
            && public.get("reference").is_none()
        {
            continue;
        }
        let seed_owner = item.definition["seedOwner"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok());
        let seed_id = item.definition["seedSource"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .unwrap_or(item.id);
        let original = if seed_owner.is_none_or(|owner| owner == character) {
            original.get(&seed_id)
        } else {
            None
        };
        // Existing Builder clients distinguish an empty personal alias from
        // the localized caption supplied by the Inventory endpoint.
        let legacy_alias = original
            .and_then(|row| row["name"].as_str())
            .filter(|name| name.trim().is_empty());
        let name = if item.definition["customName"] != true && legacy_alias.is_some() {
            json!(legacy_alias)
        } else {
            public["name"].clone()
        };
        let mut row = json!({"id":item.id,"quantity":item.quantity,"name":name,"description":public["description"]});
        if let Some(reference) = public.get("reference") {
            row["reference"] = reference.clone();
        }
        items.push(row);
    }
    state["items"] = json!(items);
    Ok(())
}

// Older transcriptions deliberately stored the personal alias and description
// as empty strings when the Compendium provided them. Resolve the visible pin
// without mutating that archival value or revealing an unidentified source.
async fn legacy_caption(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &super::super::GameActor,
    item: &super::super::inventory::Item,
    view: &mut Value,
) -> Result<()> {
    use super::super::inventory::{self, Field};
    let Some(reference) = super::resources::read_reference(&view["reference"]) else {
        return Ok(());
    };
    let missing = |field: &str| {
        view[field]
            .as_str()
            .is_none_or(|value| value.trim().is_empty())
    };
    let restore_name = missing("name")
        && inventory::has_property_access(tx, campaign, actor, item, Field::Name).await?;
    if !restore_name {
        return Ok(());
    }
    let release = item
        .definition
        .pointer("/mechanics/releaseId")
        .and_then(Value::as_str)
        .and_then(|id| Uuid::parse_str(id).ok());
    let result: Option<String> = sqlx::query_scalar(
        "SELECT localized.summary->>'name'
         FROM grimoria.catalog_entry_details e
         JOIN grimoria.catalog_releases r ON r.id=e.release_id
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,
            COALESCE((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$2),'it')) localized
         WHERE (r.campaign_id=$1 OR r.campaign_id IS NULL)
           AND (e.pack_id,e.version,e.entry_id,e.revision)=($3,$4,$5,$6)
           AND ($7::uuid IS NULL OR e.release_id=$7)
         ORDER BY r.campaign_id NULLS LAST LIMIT 1",
    ).bind(campaign).bind(actor.account_id).bind(&reference.pack_id).bind(&reference.pack_version)
        .bind(&reference.entry_id).bind(reference.revision).bind(release).fetch_optional(&mut **tx).await?;
    view["name"] = json!(result.unwrap_or_else(|| "Oggetto trascritto".into()));
    Ok(())
}
