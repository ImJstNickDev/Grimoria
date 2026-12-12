use std::collections::BTreeSet;

use grimoria_compendium::{
    builder::{Ability, RuntimeStatistics},
    hit_points::HitPoints,
    rules::{AttackMode, Context, Definition, ItemState, Stat, Trigger, Truth},
    semantic::{SHIELD, equipment_has_tag},
};
use uuid::Uuid;

use super::{CombatItem, armor_training, attunement_required};
use crate::platform::equipment_errata::BOW_TAG;
use serde_json::Value;

#[derive(Clone, Copy)]
enum Window<'a> {
    Sheet,
    Weapon {
        item: &'a CombatItem,
        legacy_bow: bool,
    },
    Defense {
        mode: AttackMode,
        held_shield: Option<(Uuid, Truth)>,
    },
}

struct Facts<'a, 'stats> {
    items: &'a [CombatItem],
    source: &'a CombatItem,
    window: Window<'a>,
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
            ItemState::Held => match self.window {
                // This preview assumes the selected weapon is the weapon being held.
                Window::Weapon { item, .. } if item.id == self.source.id => Truth::True,
                Window::Defense {
                    held_shield: Some((id, held)),
                    ..
                } if id == self.source.id => held,
                _ => Truth::Unknown,
            },
        }
    }

    fn attack_weapon_tag(&self, tag: &str) -> Truth {
        if let Window::Weapon { item, legacy_bow } = self.window {
            (equipment_has_tag(&item.definition["mechanics"], tag)
                || (tag == BOW_TAG && legacy_bow))
                .into()
        } else {
            Truth::Unknown
        }
    }

    fn attack_with_source(&self) -> Truth {
        if let Window::Weapon { item, .. } = self.window {
            (item.id == self.source.id).into()
        } else {
            Truth::Unknown
        }
    }

    fn incoming_attack_mode(&self) -> Option<AttackMode> {
        match self.window {
            Window::Defense { mode, .. } => Some(mode),
            _ => None,
        }
    }
}

fn rules<'a, 'stats>(
    items: &'a [CombatItem],
    window: Window<'a>,
    hit_points: Option<HitPoints>,
    stats: &'stats RuntimeStatistics,
) -> impl Iterator<Item = (Facts<'a, 'stats>, Definition)> {
    let mut counted = BTreeSet::new();
    items.iter().filter_map(move |item| {
        let facts = Facts {
            items,
            source: item,
            window,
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
    armor_contributions(items, Window::Sheet, Stat::ArmorClass, hit_points, stats)
}

pub(super) fn defense_bonuses<'a>(
    items: &'a [CombatItem],
    mode: AttackMode,
    shield_held: Option<bool>,
    report: &Value,
    build: &Value,
    hit_points: Option<HitPoints>,
    stats: &RuntimeStatistics,
) -> Vec<(&'a CombatItem, i32)> {
    let held_shield = shield_held.and_then(|held| {
        let mut shields = items.iter().filter(|item| {
            item.equipped && equipment_has_tag(&item.definition["mechanics"], SHIELD)
        });
        let first = shields.next();
        first
            .filter(|item| {
                item.canonical
                    && shields.next().is_none()
                    && armor_training(&item.definition, report, build) != Some(false)
            })
            .map(|item| (item.id, held.into()))
    });
    armor_contributions(
        items,
        Window::Defense { mode, held_shield },
        Stat::DefenseArmorClass,
        hit_points,
        stats,
    )
}

fn armor_contributions<'a>(
    items: &'a [CombatItem],
    window: Window<'a>,
    stat: Stat,
    hit_points: Option<HitPoints>,
    stats: &RuntimeStatistics,
) -> Vec<(&'a CombatItem, i32)> {
    rules(items, window, hit_points, stats)
        .filter_map(|(facts, definition)| {
            let row = definition
                .contributions
                .iter()
                .find(|row| row.stat == stat)?;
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
    let window = Window::Weapon {
        item: weapon,
        legacy_bow,
    };
    for (facts, definition) in rules(items, window, hit_points, stats) {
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
