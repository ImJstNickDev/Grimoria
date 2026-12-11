use std::collections::BTreeSet;

use grimoria_compendium::{
    builder::{Ability, RuntimeStatistics},
    hit_points::HitPoints,
    rules::{Context, Definition, ItemState, Stat, Trigger, Truth},
    semantic::equipment_has_tag,
};

use super::{CombatItem, attunement_required};
use crate::platform::equipment_errata::BOW_TAG;

struct Facts<'a, 'stats> {
    items: &'a [CombatItem],
    source: &'a CombatItem,
    weapon: Option<&'a CombatItem>,
    legacy_bow: bool,
    hit_points: Option<HitPoints>,
    stats: &'stats RuntimeStatistics,
}

impl Context for Facts<'_, '_> {
    fn equipped_tag(&self, tag: &str) -> Truth {
        self.items
            .iter()
            .any(|item| item.equipped && equipment_has_tag(&item.definition["mechanics"], tag))
            .into()
    }

    fn incapacitated(&self) -> Truth {
        Truth::Unknown
    }

    fn ability_modifier(&self, ability: Ability) -> Option<i32> {
        let value = self
            .stats
            .values
            .get(&format!("ability.{}.modifier", ability.key()))?
            .value;
        (value.fract() == 0.0 && (-5.0..=10.0).contains(&value)).then_some(value as i32)
    }

    fn hit_points(&self) -> Option<HitPoints> {
        self.hit_points
    }

    fn item_state(&self, state: ItemState) -> Truth {
        match state {
            ItemState::Possessed => Truth::True,
            ItemState::Equipped => self.source.equipped.into(),
            ItemState::Attuned if self.source.canonical => self.source.attuned.into(),
            ItemState::Attuned => Truth::Unknown,
            // This preview assumes the selected weapon is the weapon being held.
            ItemState::Held if self.attack_with_source() == Truth::True => Truth::True,
            ItemState::Held => Truth::Unknown,
        }
    }

    fn attack_weapon_tag(&self, tag: &str) -> Truth {
        self.weapon.map_or(Truth::Unknown, |weapon| {
            (equipment_has_tag(&weapon.definition["mechanics"], tag)
                || (tag == BOW_TAG && self.legacy_bow))
                .into()
        })
    }

    fn attack_with_source(&self) -> Truth {
        self.weapon.map_or(Truth::Unknown, |weapon| {
            (weapon.id == self.source.id).into()
        })
    }
}

fn rules<'a, 'stats>(
    items: &'a [CombatItem],
    weapon: Option<&'a CombatItem>,
    legacy_bow: bool,
    hit_points: Option<HitPoints>,
    stats: &'stats RuntimeStatistics,
) -> impl Iterator<Item = (Facts<'a, 'stats>, Definition)> {
    let mut counted = BTreeSet::new();
    items.iter().filter_map(move |item| {
        let facts = Facts {
            items,
            source: item,
            weapon,
            legacy_bow,
            hit_points,
            stats,
        };
        if attunement_required(&item.definition)
            && facts.item_state(ItemState::Attuned) != Truth::True
        {
            return None;
        }

        let definition = if let Some(raw) = item.definition.pointer("/mechanics/data/rules") {
            serde_json::from_value::<Definition>(raw.clone()).ok()?
        } else {
            item.rule()?.passive_definition()?
        };
        if definition.trigger != Trigger::ItemPassive
            || definition.validate().is_err()
            || definition.requirement(&facts) != Truth::True
            || item
                .reference()
                .is_some_and(|reference| !counted.insert(reference))
        {
            return None;
        }
        Some((facts, definition))
    })
}

pub(super) fn armor_bonuses<'a>(
    items: &'a [CombatItem],
    hit_points: Option<HitPoints>,
    stats: &RuntimeStatistics,
) -> Vec<(&'a CombatItem, i32)> {
    rules(items, None, false, hit_points, stats)
        .filter_map(|(facts, definition)| {
            let row = definition
                .contributions
                .iter()
                .find(|row| row.stat == Stat::ArmorClass)?;
            let amount = row.value.as_ref()?.evaluate(&facts).ok()?;
            Some((facts.source, amount))
        })
        .collect()
}

#[derive(Default)]
pub(in crate::platform::game::runtime) struct WeaponBonuses {
    pub attack: i32,
    pub damage: i32,
    pub proficiency: bool,
}

pub(in crate::platform::game::runtime) fn weapon_bonuses(
    items: &[CombatItem],
    weapon: &CombatItem,
    legacy_bow: bool,
    hit_points: Option<HitPoints>,
    stats: &RuntimeStatistics,
) -> WeaponBonuses {
    let mut bonuses = WeaponBonuses::default();
    for (facts, definition) in rules(items, Some(weapon), legacy_bow, hit_points, stats) {
        for row in definition.contributions {
            let total = match row.stat {
                Stat::WeaponAttack => &mut bonuses.attack,
                Stat::WeaponDamage => &mut bonuses.damage,
                Stat::WeaponProficiency => {
                    bonuses.proficiency = true;
                    continue;
                }
                _ => continue,
            };
            if let Some(amount) = row.value.and_then(|expr| expr.evaluate(&facts).ok()) {
                *total = total.saturating_add(amount);
            }
        }
    }
    bonuses
}
