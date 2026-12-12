use std::collections::BTreeSet;

use grimoria_compendium::builder::{
    ArmorTraining, Contribution, DerivedValue, EntryRef, ModifierOperation, RuntimeStatistics,
};
use grimoria_compendium::rules::AttackMode;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{SheetItems, attunement_required, charges, seed, weapon_allocation};
use crate::platform::game::runtime::resources::{read_reference, rows};
use crate::platform::{
    Result,
    builder::storage::SheetReference,
    equipment_errata::EquipmentRule,
    game::{
        BonusActionCapability, BonusActionOption, GameActor, Tx,
        inventory::{self, Field},
        transformation,
    },
};

pub(in crate::platform::game::runtime) mod passive;

pub(in crate::platform::game::runtime) fn kind(definition: &Value) -> Option<&str> {
    if EquipmentRule::for_item(definition).is_some_and(EquipmentRule::catalog_only) {
        return definition["mechanics"]["kind"].as_str();
    }
    grimoria_compendium::semantic::effective_kind(&definition["mechanics"])
}

pub(in crate::platform::game::runtime) fn base_data(definition: &Value) -> &Value {
    grimoria_compendium::semantic::base_data(&definition["mechanics"])
}

pub(super) fn can_equip(definition: &Value) -> bool {
    let rule = EquipmentRule::for_item(definition);
    if let Some(rule) = rule {
        if rule.catalog_only() {
            return false;
        }
        if rule.wears_bracers() {
            return true;
        }
    }
    matches!(kind(definition), Some("weapon" | "armor" | "shield"))
        || charges::spend_requires_wearing(definition)
        || grimoria_compendium::semantic::casting_implement(&definition["mechanics"])
        || definition["mechanics"]["data"]["rules"]["trigger"] == "itemPassive"
        || rows(&definition["mechanics"]["data"]["itemCasting"])
            .any(|row| row["requiresEquipped"] == true)
        || rows(&definition["mechanics"]["data"]["modifiers"])
            .any(|modifier| !rule.is_some_and(|rule| rule.suppresses(modifier)))
}

pub(in crate::platform) struct CombatItem {
    pub(in crate::platform::game::runtime) id: Uuid,
    pub(in crate::platform::game::runtime) canonical: bool,
    pub(in crate::platform::game::runtime) definition: Value,
    pub(in crate::platform::game::runtime) equipped: bool,
    pub(super) attuned: bool,
    pub(in crate::platform::game::runtime) magically_suppressed: bool,
    pub(in crate::platform::game::runtime) visible: bool,
    pub(in crate::platform::game::runtime) visible_reference: bool,
    pub(in crate::platform::game::runtime) name: String,
    pub(super) allocation: Option<(u8, weapon_allocation::Holding)>,
}

impl CombatItem {
    pub(in crate::platform) fn worn_armor(&self) -> bool {
        self.equipped
            && grimoria_compendium::semantic::equipment_has_tag(
                &self.definition["mechanics"],
                grimoria_compendium::semantic::ARMOR,
            )
    }

    pub(in crate::platform::game::runtime) fn active(&self) -> bool {
        self.equipped && self.magic_available()
    }

    pub(in crate::platform::game::runtime) fn magic_available(&self) -> bool {
        !self.magically_suppressed && (!attunement_required(&self.definition) || self.attuned)
    }

    pub(in crate::platform::game::runtime) fn reference(&self) -> Option<EntryRef> {
        read_reference(&self.definition["reference"])
    }

    pub(in crate::platform::game::runtime) fn weapon_adjustment(&self, statistic: &str) -> i32 {
        if self.active() {
            let bonus = weapon_allocation::definition(&self.definition)
                .and_then(|rule| {
                    let armor = self.allocation.map_or(0, |(armor, _)| armor);
                    match statistic {
                        "attack" => rule.remaining(armor),
                        "damage" => rule.damage(armor),
                        _ => None,
                    }
                })
                .unwrap_or_default();
            modifiers(&self.definition, statistic).fold(i32::from(bonus), i32::saturating_add)
        } else {
            0
        }
    }

    pub(in crate::platform::game::runtime) fn rule(&self) -> Option<EquipmentRule> {
        EquipmentRule::for_item(&self.definition)
    }

    pub(in crate::platform::game::runtime) fn allocation_view(&self) -> Option<Value> {
        let rule = weapon_allocation::definition(&self.definition)?;
        if !self.active() {
            return None;
        }
        Some(json!({
            "total": rule.total,
            "trigger": rule.trigger,
            "armor": self.allocation.map(|(armor, _)| armor),
            "held": self.holding() == weapon_allocation::Holding::Held,
        }))
    }

    pub(in crate::platform::game::runtime) fn holding(&self) -> weapon_allocation::Holding {
        self.allocation
            .map_or(weapon_allocation::Holding::Unobserved, |(_, holding)| {
                holding
            })
    }

    fn allocated_armor(&self) -> Option<u8> {
        let (armor, held) = self.allocation?;
        let rule = weapon_allocation::definition(&self.definition)?;
        (armor > 0
            && self.magic_available()
            && (!rule.requires_held()
                || (self.equipped && held == weapon_allocation::Holding::Held)))
            .then_some(armor)
    }
}

pub(in crate::platform) async fn combat_items(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
    state: &Value,
    build: &Value,
    pins: &[SheetReference],
    inventory: &SheetItems,
) -> Result<(bool, Vec<CombatItem>)> {
    if crate::platform::game::transformation::melds_equipment(state)? {
        return Ok((true, Vec::new()));
    }
    let seeded = &inventory.seeded;
    let allocations = if inventory
        .owned
        .iter()
        .any(|item| weapon_allocation::definition(&item.definition).is_some())
    {
        weapon_allocation::active(tx, campaign, character).await?
    } else {
        Vec::new()
    };
    let mut owned = Vec::new();
    for item in inventory.owned.iter().filter(|item| {
        (item.runtime["equipped"] == true
            || item.definition["mechanics"]["data"]["rules"]["trigger"] == "itemPassive"
            || weapon_allocation::definition(&item.definition)
                .is_some_and(|rule| !rule.requires_held()))
            && !EquipmentRule::for_item(&item.definition).is_some_and(EquipmentRule::catalog_only)
    }) {
        if !crate::platform::game::transformation::equipment_available(state, Some(item.id))? {
            continue;
        }
        let public = inventory::definition_visible(tx, campaign, actor, item).await?;
        let visible = public
            && inventory::has_property_access(tx, campaign, actor, item, Field::Mechanics).await?;
        let mut projected = inventory::view_item(tx, campaign, actor, item).await?;
        if kind(&item.definition) == Some("weapon") {
            super::legacy_caption(tx, campaign, actor, item, &mut projected).await?;
        }
        let visible_reference = visible && projected.get("reference").is_some();
        let name = projected["name"]
            .as_str()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or("Oggetto")
            .to_owned();
        let mut definition = item.definition.clone();
        if let Some(rule) = EquipmentRule::for_item(&definition)
            && let Some(mechanics) = definition.get_mut("mechanics")
        {
            rule.project_mechanics(mechanics);
        }
        owned.push(CombatItem {
            id: item.id,
            canonical: true,
            name,
            allocation: allocations
                .iter()
                .find(|allocation| allocation.item_id == item.id && allocation.matches(&definition))
                .map(|allocation| (allocation.armor(), allocation.holding(item.revision))),
            definition,
            equipped: item.runtime["equipped"] == true,
            magically_suppressed: crate::platform::game::effects::suppression::item_suppressed(
                state,
                item.id,
                &item.definition,
            )?,
            attuned: item.runtime["attuned"] == true
                && super::attunement::meets_stored_requirement(tx, campaign, actor, item).await?,
            visible,
            visible_reference,
        });
    }
    let equipped: BTreeSet<_> = rows(&build["equipped"])
        .filter_map(read_reference)
        .collect();
    if !equipped.is_empty()
        && rows(&state["items"])
            .enumerate()
            .any(|(index, item)| !seeded.contains(&seed::legacy_id(character, index, item)))
    {
        let legacy = seed::legacy_definitions(tx, campaign, character, state).await?;
        for (index, item) in rows(&state["items"]).enumerate() {
            let id = seed::legacy_id(character, index, item);
            if seeded.contains(&id)
                || !crate::platform::game::transformation::equipment_available(state, Some(id))?
            {
                continue;
            }
            let Some(reference) =
                read_reference(&item["reference"]).filter(|r| equipped.contains(r))
            else {
                continue;
            };
            let Some((name, mechanics)) = legacy.get(&reference) else {
                continue;
            };
            let definition = json!({"name":name,"reference":reference,"mechanics":mechanics});
            if EquipmentRule::for_item(&definition).is_some_and(EquipmentRule::catalog_only) {
                continue;
            }
            let visible = pins
                .iter()
                .any(|pin| super::super::resources::same_reference(pin, &reference));
            owned.push(CombatItem {
                id,
                magically_suppressed: crate::platform::game::effects::suppression::item_suppressed(
                    state,
                    id,
                    &definition,
                )?,
                canonical: false,
                name: name.clone(),
                definition,
                equipped: true,
                attuned: false,
                visible,
                visible_reference: visible,
                allocation: None,
            });
        }
    }
    let initialized = !seeded.is_empty() || !inventory.owned.is_empty() || !owned.is_empty();
    Ok((initialized, owned))
}

pub(in crate::platform) fn bonus_action_options(gear: &[CombatItem]) -> Vec<BonusActionOption> {
    gear.iter()
        .filter(|item| {
            item.active()
                && item.reference().is_some_and(|reference| {
                    reference.pack_id == "official.dmg"
                        && reference.legacy_revision() == Some(3)
                        && reference.entry_id == "magic-item.dmg.scimitar-of-speed"
                })
        })
        .map(|item| BonusActionOption {
            label: if item.visible {
                format!("Attacco al tavolo · {}", item.name)
            } else {
                "Opzione da equipaggiamento riservato".to_owned()
            },
            capabilities: vec![BonusActionCapability::Attack],
        })
        .collect()
}

#[cfg(test)]
mod bonus_action_tests {
    use super::*;

    #[test]
    fn an_equipped_scimitar_with_dash_in_its_name_still_grants_only_an_attack() {
        let item = CombatItem {
            id: Uuid::nil(),
            canonical: true,
            definition: json!({"reference": {
                "packId": "official.dmg",
                "packVersion": "1.3.0",
                "entryId": "magic-item.dmg.scimitar-of-speed",
                "revision": 3,
            }}),
            equipped: true,
            attuned: true,
            magically_suppressed: false,
            visible: true,
            visible_reference: true,
            name: "Lama dello Scatto".into(),
            allocation: None,
        };
        let choices = bonus_action_options(&[item]);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].label, "Attacco al tavolo · Lama dello Scatto");
        assert!(matches!(
            choices[0].capabilities.as_slice(),
            [BonusActionCapability::Attack]
        ));
    }
}

fn modifiers<'a>(definition: &'a Value, stat: &'a str) -> impl Iterator<Item = i32> {
    let rule = EquipmentRule::for_item(definition);
    rows(&definition["mechanics"]["data"]["modifiers"])
        .filter(move |m| {
            m["stat"] == stat
                && m["operation"] == "add"
                && m.get("condition").is_none()
                && !rule.is_some_and(|rule| rule.suppresses(m))
        })
        .filter_map(|m| m["value"].as_i64().and_then(|n| i32::try_from(n).ok()))
}

fn add(
    stat: &mut DerivedValue,
    item: Option<&CombatItem>,
    amount: f64,
    description: &str,
    operation: ModifierOperation,
) {
    stat.apply_runtime_contribution(Contribution {
        source: item
            .filter(|i| i.visible_reference)
            .and_then(CombatItem::reference),
        level: None,
        operation,
        amount,
        description: description.into(),
        applied: true,
    });
    if item.is_some_and(|item| !item.visible) {
        stat.contributions.pop();
    }
}

pub(in crate::platform) fn apply_attack_defense(
    stats: &mut RuntimeStatistics,
    items: &[CombatItem],
    mode: AttackMode,
    shield_held: Option<bool>,
    report: Option<&Value>,
    build: &Value,
    state: &Value,
) -> Option<i32> {
    let ac = stats.values.get("armor.class")?;
    if ac.override_value.is_some() {
        return None;
    }
    let hit_points = crate::platform::game::effects::exhaustion::hit_points(state).ok();
    let bonuses = passive::defense_bonuses(
        items,
        mode,
        shield_held,
        report.unwrap_or(&Value::Null),
        build,
        hit_points,
        stats,
    );
    if bonuses.is_empty() {
        return None;
    }
    let ac = stats.values.get_mut("armor.class")?;
    let mut total = 0i32;
    for (item, amount) in bonuses {
        add(
            ac,
            Some(item),
            f64::from(amount),
            "Bonus alla CA contro l’attacco",
            ModifierOperation::Add,
        );
        total = total.saturating_add(amount);
    }
    Some(total)
}

struct AlternativeArmor {
    base: f64,
    modifier: f64,
    name: String,
    source: Option<EntryRef>,
}

fn alternative_armor(
    stats: &RuntimeStatistics,
    state: &Value,
    pins: &[SheetReference],
    dexterity: f64,
) -> Option<AlternativeArmor> {
    let mut best = None;
    let mut highest = 10.0 + dexterity;
    let mut formulas = crate::platform::game::effects::armor_formulas(state);
    formulas.sort_by_key(|formula| formula.0);
    for (id, name, base, ability) in formulas {
        let Some(modifier) = stats
            .values
            .get(&format!("ability.{ability}.modifier"))
            .map(|v| v.value)
        else {
            continue;
        };
        let base = f64::from(base);
        if base + modifier <= highest {
            continue;
        }
        let pin = rows(&state["effects"])
            .find(|effect| effect["id"] == id.to_string())
            .and_then(|effect| read_reference(&effect["reference"]))
            .and_then(|r| {
                pins.iter()
                    .find(|p| super::super::resources::same_reference(p, &r))
            });
        highest = base + modifier;
        best = Some(AlternativeArmor {
            base,
            modifier,
            name: pin.map_or(name, |p| p.name.clone()),
            source: pin.map(super::super::resources::entry_reference),
        });
    }
    best
}

fn armor_stat(
    stat: &mut DerivedValue,
    dexterity: f64,
    armor: Option<&CombatItem>,
    shield: Option<&CombatItem>,
    alternative: Option<&AlternativeArmor>,
) {
    let natural = armor.map(|item| base_data(&item.definition));
    let base = natural
        .and_then(|data| data["armorClass"].as_f64())
        .unwrap_or_else(|| alternative.map_or(10.0, |f| f.base));
    let dexterity = match natural {
        Some(data) if data["category"] == "heavy" => 0.0,
        Some(data) => data["dexterityCap"]
            .as_f64()
            .map_or(dexterity, |cap| dexterity.min(cap)),
        None => alternative.map_or(dexterity, |f| f.modifier),
    };
    let previous = std::mem::take(&mut stat.contributions);
    let override_value = stat.override_value;
    stat.base = if armor.is_some_and(|i| !i.visible) {
        10.0
    } else {
        base
    };
    stat.value = base;
    stat.override_value = None;
    add(
        stat,
        armor,
        base,
        if armor.is_some() {
            "Armatura equipaggiata"
        } else if let Some(alternative) = alternative {
            &alternative.name
        } else {
            "Base senza armatura"
        },
        ModifierOperation::Set,
    );
    if let Some(alternative) = alternative
        && let Some(base) = stat.contributions.last_mut()
    {
        base.source = alternative.source.clone();
    }
    if !armor.is_some_and(|item| !item.visible) {
        add(
            stat,
            None,
            dexterity,
            if alternative.is_some() {
                "Modificatore della formula"
            } else {
                "Modificatore di Destrezza"
            },
            ModifierOperation::Add,
        );
    } else {
        stat.value += dexterity;
    }
    if let Some(shield) = shield
        && let Some(bonus) = base_data(&shield.definition)["armorBonus"].as_f64()
    {
        add(
            stat,
            Some(shield),
            bonus,
            "Scudo equipaggiato",
            ModifierOperation::Add,
        );
    }
    for item in previous.into_iter().filter(|contribution| {
        !matches!(
            contribution.description.as_str(),
            "Armatura equipaggiata"
                | "Base senza armatura"
                | "Modificatore di Destrezza"
                | "Scudo equipaggiato"
                | "Scudo"
        ) && !contribution
            .source
            .as_ref()
            .is_some_and(|r| r.entry_id.starts_with("armor.") || r.entry_id.starts_with("shield."))
    }) {
        stat.apply_runtime_contribution(item);
    }
    stat.override_value = override_value;
    if let Some(value) = override_value {
        stat.value = value;
    }
}

pub(in crate::platform::game::runtime) fn armor_training(
    definition: &Value,
    report: &Value,
    build: &Value,
) -> Option<bool> {
    let source = read_reference(&build["classes"][0])?;
    let kind = kind(definition)?;
    let category = base_data(definition)["category"].as_str();
    if let Some(profile) = report.get("armorTraining") {
        let training: ArmorTraining = serde::Deserialize::deserialize(profile).ok()?;
        return training.trained(&source, kind, category);
    }
    if !source.uses_revised_armor_training() {
        return None;
    }
    let proficiency = match kind {
        "shield" => "shield.phb-2024.shield".to_owned(),
        "armor" => format!("proficiency.phb-2024.{}-armor", category?),
        _ => return None,
    };
    Some(
        report
            .pointer("/stats/proficiencies")?
            .as_array()?
            .iter()
            .any(|entry| {
                read_reference(&entry["entry"]).is_some_and(|r| {
                    r.pack_id == source.pack_id
                        && r.pack_version == source.pack_version
                        && r.legacy_revision() == Some(1)
                        && r.entry_id == proficiency
                })
            }),
    )
}

fn apply_sentinel_shield(stats: &mut RuntimeStatistics, item: &CombatItem) {
    let Some(perception) = stats.values.get_mut("skill.perception") else {
        return;
    };
    let has = |operation| {
        perception
            .contributions
            .iter()
            .any(|row| row.operation == operation && row.applied)
    };
    let already_advantage = has(ModifierOperation::Advantage);
    add(
        perception,
        Some(item),
        0.0,
        "Vantaggio a Percezione",
        ModifierOperation::Advantage,
    );
    if !already_advantage && let Some(passive) = stats.values.get_mut("perception.passive") {
        add(
            passive,
            Some(item),
            5.0,
            "Percezione passiva con scudo",
            ModifierOperation::Add,
        );
    }
}

pub(in crate::platform) fn apply_statistics(
    stats: &mut RuntimeStatistics,
    items: &[CombatItem],
    report: Option<&Value>,
    build: &Value,
    state: &Value,
    pins: &[SheetReference],
) {
    let armor = items.iter().find(|item| {
        item.equipped
            && kind(&item.definition) == Some("armor")
            && base_data(&item.definition)["armorClass"].is_number()
    });
    let equipped_shield = items.iter().find(|item| {
        item.equipped
            && grimoria_compendium::semantic::equipment_has_tag(
                &item.definition["mechanics"],
                grimoria_compendium::semantic::SHIELD,
            )
    });
    let rules = report.unwrap_or(&Value::Null);
    let shield = equipped_shield
        .filter(|item| armor_training(&item.definition, rules, build) != Some(false));
    let unarmored = !items.iter().any(CombatItem::worn_armor);
    let untrained_armor =
        armor.filter(|item| armor_training(&item.definition, rules, build) == Some(false));
    let manual = report
        .and_then(|report| report.pointer("/armorClassPolicy/mode"))
        .is_some_and(|v| v == "manual");
    let dexterity = stats
        .values
        .get("ability.dex.modifier")
        .map(|stat| stat.value);
    let strength = stats.values.get("ability.str").map(|stat| stat.value);
    if !manual && let Some(dexterity) = dexterity {
        let declared_policy = report
            .and_then(|report| report.pointer("/armorClassPolicy/mode"))
            .is_some();
        if !declared_policy && !stats.values.contains_key("armor.class") {
            stats.values.insert(
                "armor.class".into(),
                DerivedValue {
                    base: 10.0,
                    value: 10.0,
                    unit: None,
                    contributions: Vec::new(),
                    override_value: None,
                },
            );
        }
        let mut alternative = unarmored
            .then(|| alternative_armor(stats, state, pins, dexterity))
            .flatten();
        if unarmored
            && transformation::is_effective(state)
            && let Some(natural) = stats.values.get("armor.class")
            && alternative
                .as_ref()
                .is_none_or(|formula| natural.base >= formula.base + formula.modifier)
        {
            alternative = Some(AlternativeArmor {
                base: natural.base,
                modifier: 0.0,
                name: "Profilo della forma".into(),
                source: natural
                    .contributions
                    .first()
                    .and_then(|row| row.source.clone()),
            });
        }
        if let Some(stat) = stats.values.get_mut("armor.class") {
            armor_stat(stat, dexterity, armor, shield, alternative.as_ref());
            if armor.is_some()
                && let Some(source) = super::styles::Styles::from_report(rules).defense
                && !stat
                    .contributions
                    .iter()
                    .any(|entry| entry.source.as_ref() == Some(&source))
            {
                stat.apply_runtime_contribution(Contribution {
                    source: Some(source),
                    level: None,
                    operation: ModifierOperation::Add,
                    amount: 1.0,
                    description: "Stile di combattimento · Difesa".into(),
                    applied: true,
                });
            }
        }
    }
    if let Some(sentinel) = items.iter().find(|item| {
        item.active()
            && item.reference().is_some_and(|r| {
                r.pack_id == "official.dmg"
                    && r.legacy_revision() == Some(3)
                    && r.entry_id == "magic-item.dmg.sentinel-shield"
            })
    }) {
        apply_sentinel_shield(stats, sentinel);
    }
    let hit_points = crate::platform::game::effects::exhaustion::hit_points(state).ok();
    let armor_bonuses = passive::armor_bonuses(items, hit_points, stats);
    for (key, stat) in &mut stats.values {
        if let Some(armor) = untrained_armor.filter(|item| item.visible)
            && matches!(
                key.as_str(),
                "initiative"
                    | "saving-throw.str"
                    | "saving-throw.dex"
                    | "skill.athletics"
                    | "skill.acrobatics"
                    | "skill.sleight-of-hand"
                    | "skill.stealth"
            )
        {
            add(
                stat,
                Some(armor),
                0.0,
                "Armatura senza addestramento",
                ModifierOperation::Disadvantage,
            );
        }
        if key.starts_with("movement.") {
            let old_penalty: f64 = stat
                .contributions
                .iter()
                .filter(|c| {
                    matches!(
                        c.description.as_str(),
                        "Requisito di Forza dell’armatura equipaggiata" | "Velocità minima"
                    ) && c.applied
                })
                .map(|c| c.amount)
                .sum();
            stat.contributions.retain(|c| {
                !matches!(
                    c.description.as_str(),
                    "Requisito di Forza dell’armatura equipaggiata" | "Velocità minima"
                )
            });
            if stat.override_value.is_none() {
                stat.value -= old_penalty;
            }
            if let Some(armor) = armor
                && strength
                    .zip(base_data(&armor.definition)["strengthRequired"].as_f64())
                    .is_some_and(|(score, required)| score < required)
            {
                add(
                    stat,
                    Some(armor),
                    -10.0,
                    "Requisito di Forza dell’armatura equipaggiata",
                    ModifierOperation::Add,
                );
                if stat.value < 0.0 && stat.override_value.is_none() {
                    stat.value = 0.0;
                }
            }
        }
        if key == "skill.stealth"
            && let Some(armor) = armor.filter(|armor| {
                armor.visible && base_data(&armor.definition)["stealthDisadvantage"] == true
            })
        {
            add(
                stat,
                Some(armor),
                0.0,
                "Svantaggio a Furtività",
                ModifierOperation::Disadvantage,
            );
        }
        let statistic = match key.as_str() {
            "armor.class" => Some("armorClass"),
            _ if key.starts_with("saving-throw.") => Some("savingThrow"),
            _ => None,
        };
        if let Some(statistic) = statistic {
            if statistic == "armorClass" {
                for (item, amount) in &armor_bonuses {
                    add(
                        stat,
                        Some(item),
                        f64::from(*amount),
                        "Bonus dell’equipaggiamento",
                        ModifierOperation::Add,
                    );
                }
                for item in items {
                    if let Some(armor) = item.allocated_armor() {
                        add(
                            stat,
                            Some(item),
                            f64::from(armor),
                            "Ripartizione dell’arma",
                            ModifierOperation::Add,
                        );
                    }
                }
            }
            for item in items.iter().filter(|item| item.active()) {
                for amount in modifiers(&item.definition, statistic) {
                    add(
                        stat,
                        Some(item),
                        f64::from(amount),
                        "Bonus dell’equipaggiamento",
                        ModifierOperation::Add,
                    );
                }
            }
        }
    }
}

// Builder picks are provenance once operational inventory exists.
pub(in crate::platform) fn effective_build(build: &Value, items: &[CombatItem]) -> Value {
    let mut projected = build.clone();
    projected["equipped"] = json!(
        items
            .iter()
            .filter(|item| item.active() && item.visible_reference)
            .filter_map(CombatItem::reference)
            .collect::<Vec<_>>()
    );
    projected
}
