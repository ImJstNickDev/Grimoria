use grimoria_compendium::builder::EntryRef;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::platform::game::runtime::resources::{read_reference, rows, same_reference};
use crate::platform::{
    Result,
    builder::storage::{SheetReference, sheet_references},
    game::{
        GameActor, Tx,
        inventory::{self, Sheet},
    },
};

pub(super) struct Capacity {
    pub maximum: usize,
    pub savant: bool,
    source: Option<EntryRef>,
}

fn qualify(reference: &EntryRef) -> Option<(usize, bool)> {
    if reference.pack_version != "1.3.0" || reference.revision != 3 {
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
