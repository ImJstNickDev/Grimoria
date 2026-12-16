use grimoria_compendium::{
    hit_points::{Applicability, AttackSource, Defense, DefenseKind},
    rules::ItemDamageDefense,
};
use serde_json::Value;
use uuid::Uuid;

use super::{attunement, mechanics};
use crate::platform::{
    Problem, Result,
    equipment_errata::EquipmentRule,
    game::{GameActor, Tx, effects::suppression, hp::DamageProvenance, inventory, transformation},
};

pub(super) fn definition(item: &Value) -> Option<ItemDamageDefense> {
    let rule = if let Some(raw) = item.pointer("/mechanics/data/itemDamageDefense") {
        serde_json::from_value::<ItemDamageDefense>(raw.clone()).ok()?
    } else if EquipmentRule::for_item(item) == Some(EquipmentRule::MissileAttractionShield) {
        ItemDamageDefense::HeldRangedWeaponResistance { version: 1 }
    } else {
        return None;
    };
    let base = item.pointer("/mechanics/data/base/target")?.as_str()?;
    (rule.valid_for(base)
        && item.pointer("/mechanics/data/attunement") == Some(&Value::Bool(true))
        && matches!(mechanics::kind(item), Some("armor" | "shield")))
    .then_some(rule)
}

async fn active(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &inventory::Item,
    state: &Value,
) -> Result<Option<ItemDamageDefense>> {
    if item.quantity != 1 || item.runtime["equipped"] != true || item.runtime["attuned"] != true {
        return Ok(None);
    }
    let rule = definition(&item.definition);
    if rule.is_some()
        && (!transformation::equipment_available(state, Some(item.id))?
            || suppression::item_suppressed(state, item.id, &item.definition)?
            || !attunement::meets_stored_requirement(tx, campaign, actor, item).await?)
    {
        return Ok(None);
    }
    Ok(rule)
}

pub(in crate::platform) async fn shields(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
    state: &Value,
) -> Result<Vec<Value>> {
    let mut shields = Vec::new();
    for item in inventory::items(tx, campaign, character).await? {
        if matches!(
            active(tx, campaign, actor, &item, state).await?,
            Some(ItemDamageDefense::HeldRangedWeaponResistance { .. })
        ) {
            shields.push(serde_json::json!({"itemId":item.id,"itemRevision":item.revision,"name":item.definition["name"]}));
        }
    }
    Ok(shields)
}

pub(in crate::platform) async fn defenses(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
    state: &Value,
    source: Option<&DamageProvenance>,
) -> Result<Vec<Defense>> {
    let items = inventory::items(tx, campaign, character).await?;
    let attack_source = source.and_then(|source| source.attack_source);
    let shield = source.and_then(|source| source.held_shield.as_ref());
    if shield.is_some() && attack_source != Some(AttackSource::RangedWeapon) {
        return Err(Problem::bad(
            "Attesta un attacco con un’arma a distanza per verificare lo scudo.",
        ));
    }
    let mut matched_shield = false;
    let mut defenses = Vec::new();
    for item in &items {
        let Some(rule) = active(tx, campaign, actor, item, state).await? else {
            continue;
        };
        let (damage_type, applicability) = match rule {
            ItemDamageDefense::WornResistance { damage_type, .. } => {
                (Some(damage_type), Applicability::Applies)
            }
            ItemDamageDefense::HeldRangedWeaponResistance { .. } => (
                None,
                match attack_source {
                    Some(AttackSource::RangedWeapon) => {
                        if let Some(shield) = shield.filter(|shield| {
                            shield.item_id == item.id && shield.item_revision == item.revision
                        }) {
                            matched_shield = true;
                            if shield.held {
                                Applicability::Applies
                            } else {
                                Applicability::DoesNotApply
                            }
                        } else {
                            Applicability::Unknown
                        }
                    }
                    Some(_) => Applicability::DoesNotApply,
                    None => Applicability::Unknown,
                },
            ),
        };
        defenses.push(Defense {
            kind: DefenseKind::Resistance,
            damage_type,
            applicability,
        });
    }
    if shield.is_some() && !matched_shield {
        return Err(Problem::conflict(
            "Aggiorna l’istanza dello scudo equipaggiato e la sua sintonia.",
        ));
    }
    Ok(defenses)
}
