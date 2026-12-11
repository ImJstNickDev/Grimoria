use grimoria_compendium::builder::EntryRef;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::platform::game::runtime::resources::{read_reference, rows, same_reference};
use crate::platform::{
    Result,
    builder::storage::{SheetReference, sheet_references},
    game::{
        GameActor, Tx,
        inventory::{self, Item, Sheet},
    },
};

use super::super::{LockedSheet, magic, resources};

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Gate {
    Class { version: u8, class_ids: Vec<String> },
    Spellcaster { version: u8 },
}

fn class_matches(pin: &SheetReference, reference: &EntryRef, declared: &[String]) -> bool {
    let official_pack = match reference.entry_id.split('.').nth(1) {
        Some("phb-2014") => Some("official.phb-2014"),
        Some("phb-2024") => Some("official.phb-2024"),
        Some("tasha") => Some("official.tasha"),
        Some("forge-of-the-artificer") => Some("official.forge-of-the-artificer"),
        _ => None,
    };
    pin.kind == "class"
        && same_reference(pin, reference)
        && official_pack.is_none_or(|pack| pack == pin.pack_id)
        && declared.contains(&reference.entry_id)
}

pub(in super::super) fn gate(item: &Item) -> Option<&Value> {
    item.definition.pointer("/mechanics/data/attunementGate")
}

pub(in super::super) async fn permits(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    pins: &[SheetReference],
    item: &Item,
) -> Result<bool> {
    let Some(required) = gate(item) else {
        return Ok(true);
    };
    let Ok(gate) = serde_json::from_value::<Gate>(required.clone()) else {
        return Ok(false);
    };
    let savant = pins.iter().any(|pin| {
        pin.kind == "feature"
            && qualify(&resources::entry_reference(pin)).is_some_and(|(_, savant)| savant)
            && resources::acquired(pin, &sheet.report).is_some()
    });
    let override_applies = item.runtime["attuned"] == true
        && item.runtime["attunementGateOverride"]["characterId"] == json!(sheet.character_id)
        && item.runtime["attunementGateOverride"]["gate"] == *required;
    match gate {
        Gate::Class {
            version: 1,
            class_ids,
        } if !class_ids.is_empty() => Ok(savant
            || override_applies
            || resources::rows(&sheet.build["classes"])
                .filter_map(read_reference)
                .any(|reference| {
                    pins.iter()
                        .any(|pin| class_matches(pin, &reference, &class_ids))
                })),
        Gate::Spellcaster { version: 1 } => {
            if savant || override_applies {
                return Ok(true);
            }
            magic::has_nonitem_spell(tx, campaign, actor, sheet, pins).await
        }
        _ => Ok(false),
    }
}

pub(super) async fn meets_requirement(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
    item: &Item,
) -> Result<bool> {
    if gate(item).is_none() {
        return Ok(true);
    }
    let pins = sheet_references(tx, campaign, sheet.account_id, true, sheet.id).await?;
    let snapshot = LockedSheet {
        character_id: sheet.id,
        account_id: sheet.account_id,
        revision: sheet.revision,
        active: sheet.active,
        mode: sheet.mode.clone(),
        build: sheet.build.clone(),
        state: sheet.state.clone(),
        report: sheet.report.clone(),
    };
    permits(tx, campaign, actor, &snapshot, &pins, item).await
}

pub(in crate::platform) async fn meets_stored_requirement(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &Item,
) -> Result<bool> {
    if gate(item).is_none() {
        return Ok(true);
    }
    let Some(character) = item.character_id else {
        return Ok(false);
    };
    let sheet = inventory::sheet(tx, campaign, character, actor).await?;
    meets_requirement(tx, campaign, actor, &sheet, item).await
}

pub(super) struct Capacity {
    pub maximum: usize,
    pub savant: bool,
    source: Option<EntryRef>,
}

fn qualify(reference: &EntryRef) -> Option<(usize, bool)> {
    if reference.legacy_revision() != Some(3) {
        return None;
    }
    match (reference.pack_id.as_str(), reference.entry_id.as_str()) {
        (
            "official.forge-of-the-artificer",
            "feature.forge-of-the-artificer.classfeature-artificer-efa-10-magic-item-adept",
        )
        | ("official.tasha", "feature.tasha.classfeature-artificer-tce-10-magic-item-adept") => {
            Some((4, false))
        }
        ("official.tasha", "feature.tasha.classfeature-artificer-tce-14-magic-item-savant") => {
            Some((5, true))
        }
        (
            "official.forge-of-the-artificer",
            "feature.forge-of-the-artificer.classfeature-artificer-efa-18-magic-item-master",
        )
        | ("official.tasha", "feature.tasha.classfeature-artificer-tce-18-magic-item-master") => {
            Some((6, false))
        }
        _ => None,
    }
}

pub(super) fn capacity(report: &Value) -> Capacity {
    let mut capacity = Capacity {
        maximum: 3,
        savant: false,
        source: None,
    };
    for reference in rows(&report["grants"])
        .filter(|grant| grant["benefit"]["kind"] == "entry")
        .filter_map(|grant| read_reference(&grant["benefit"]["entry"]))
    {
        if let Some((maximum, savant)) = qualify(&reference) {
            capacity.savant |= savant;
            if maximum > capacity.maximum {
                capacity.maximum = maximum;
                capacity.source = Some(reference);
            }
        }
    }
    capacity
}

// Savant only qualifies explicit class, ancestry, spell or level requirements.
// Alignment and other prerequisites remain independently applicable.
pub(super) fn ignores_requirement(definition: &Value, capacity: &Capacity) -> bool {
    if !capacity.savant {
        return false;
    }
    let requirement = definition
        .pointer("/mechanics/data/attunementRequirement")
        .and_then(Value::as_str);
    matches!(
        requirement,
        Some(
            "by a bard, cleric, or druid"
                | "by a spellcaster"
                | "by a cleric or paladin"
                | "by a sorcerer, warlock, or wizard"
        )
    )
}

fn source_title(source: &Option<EntryRef>, pins: &[SheetReference]) -> Option<String> {
    let reference = source.as_ref()?;
    pins.iter()
        .find(|pin| same_reference(pin, reference))
        .map(|pin| pin.name.clone())
}

pub(in crate::platform::game) async fn attunement_view(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
) -> Result<Value> {
    let mut current = 0;
    for item in inventory::items(tx, campaign, sheet.id).await? {
        if item.runtime["attuned"] == true
            && inventory::definition_visible(tx, campaign, actor, &item).await?
            && inventory::has_property_access(
                tx,
                campaign,
                actor,
                &item,
                inventory::Field::Mechanics,
            )
            .await?
        {
            current += 1;
        }
    }
    let capacity = capacity(&sheet.report);
    let pins = if capacity.source.is_some() {
        sheet_references(tx, campaign, actor.account_id, actor.is_dm, sheet.id).await?
    } else {
        Vec::new()
    };
    Ok(
        json!({"current":current,"maximum":capacity.maximum,"reason":source_title(&capacity.source,&pins)}),
    )
}
