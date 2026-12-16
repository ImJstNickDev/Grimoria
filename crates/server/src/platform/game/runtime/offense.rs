//! Read-only combat references. Ownership is independent of permission to browse a catalog entry.
use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::{
    builder::{EntryRef, RuntimeStatistics},
    hit_points::HitPoints,
};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use super::{
    LockedSheet,
    equipment::{self, grip, mechanics, styles::Styles},
    resources::rows,
};
use crate::platform::{
    Result,
    builder::{runtime_statistics, storage::SheetReference},
    combat::AbilityCombat,
    game::{GameActor, Tx},
};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Damage {
    formula: String,
    damage_type: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Favorite {
    pub id: String,
    pub kind: &'static str,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<EntryRef>,
    damage: Vec<Damage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attack_bonus: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    save_dc: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    save_ability: Option<String>,
}

fn reference(v: &Value) -> Option<EntryRef> {
    serde_json::from_value(v.clone()).ok()
}

fn key(p: &SheetReference) -> EntryRef {
    EntryRef {
        pack_id: p.pack_id.clone(),
        pack_version: p.pack_version.clone(),
        entry_id: p.entry_id.clone(),
        revision: p.revision,
    }
}

fn base_damage(data: &Value, names: &Value) -> Vec<Damage> {
    damage_with_modifier(&data["damage"], names, 0)
}

fn damage_with_modifier(parts: &Value, names: &Value, modifier: i32) -> Vec<Damage> {
    rows(parts)
        .enumerate()
        .filter_map(|(index, part)| {
            let damage_type = names
                .get(part.pointer("/type/target")?.as_str()?)?
                .as_str()?
                .to_owned();
            let extra = if index == 0 { i64::from(modifier) } else { 0 };
            let formula = if let Some(fixed) = part["fixed"].as_i64() {
                fixed.saturating_add(extra).max(0).to_string()
            } else {
                let dice = &part["dice"];
                let mut formula =
                    format!("{}d{}", dice["count"].as_u64()?, dice["sides"].as_u64()?);
                let bonus = dice["bonus"]
                    .as_i64()
                    .unwrap_or_default()
                    .saturating_add(extra);
                if bonus != 0 {
                    formula.push_str(&format!("{bonus:+}"));
                }
                formula
            };
            Some(Damage {
                formula,
                damage_type,
            })
        })
        .collect()
}

fn statistic(stats: &RuntimeStatistics, key: &str) -> Option<i32> {
    let n = stats.values.get(key)?.value;
    (n.fract() == 0. && n >= i32::MIN as f64 && n <= i32::MAX as f64).then_some(n as i32)
}

pub(super) fn property(data: &Value, name: &str) -> bool {
    rows(&data["properties"])
        .filter_map(|row| row["target"].as_str())
        .any(|target| {
            target
                .strip_prefix("rule.phb-2024.itemproperty-")
                .or_else(|| target.strip_prefix("rule.phb-2014.itemproperty-"))
                == Some(name)
        })
}

pub(super) fn weapon_mode(data: &Value) -> Option<&'static str> {
    let tags: BTreeSet<_> = rows(&data["tags"]).filter_map(Value::as_str).collect();
    match (
        tags.contains("m") || tags.contains("melee"),
        tags.contains("r") || tags.contains("ranged"),
    ) {
        (true, false) => Some("melee"),
        (false, true) => Some("ranged"),
        _ => None,
    }
}

fn weapon_abilities(data: &Value) -> Vec<&'static str> {
    match weapon_mode(data) {
        Some(_) if property(data, "finesse") => vec!["str", "dex"],
        Some("melee") => vec!["str"],
        Some("ranged") => vec!["dex"],
        _ => Vec::new(),
    }
}

fn weapon_bonus(data: &Value, stats: &RuntimeStatistics, proficiency: bool) -> Option<i32> {
    let modifier = weapon_abilities(data)
        .into_iter()
        .map(|ability| statistic(stats, &format!("ability.{ability}.modifier")))
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .max()?;
    if proficiency {
        modifier.checked_add(statistic(stats, "proficiency.bonus")?)
    } else {
        Some(modifier)
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct WeaponOption {
    ability: &'static str,
    ability_modifier: i32,
    attack_mode: &'static str,
    grip: &'static str,
    attack_bonus: Option<i32>,
    damage: Vec<Damage>,
    available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    required_hands: Option<u8>,
}

struct WeaponLoadout {
    other_weapons: bool,
    shield: bool,
    attack: i32,
    damage: i32,
    item_proficiency: bool,
    mounted: bool,
    other_hands: grip::OtherHands,
}

fn weapon_loadout(
    items: &[mechanics::CombatItem],
    item_id: Uuid,
    legacy_bow: bool,
    hit_points: Option<HitPoints>,
    stats: &RuntimeStatistics,
    mounted: bool,
) -> WeaponLoadout {
    let mut loadout = WeaponLoadout {
        other_weapons: false,
        shield: false,
        attack: 0,
        damage: 0,
        item_proficiency: false,
        mounted,
        other_hands: grip::OtherHands::default(),
    };
    for item in items.iter().filter(|item| item.equipped) {
        if item.id == item_id {
            let bonuses =
                mechanics::passive::weapon_bonuses(items, item, legacy_bow, hit_points, stats);
            loadout.attack = item
                .weapon_adjustment("attack")
                .saturating_add(bonuses.attack);
            loadout.damage = item
                .weapon_adjustment("damage")
                .saturating_add(bonuses.damage);
            loadout.item_proficiency = bonuses.proficiency;
        } else {
            loadout
                .other_hands
                .observe(mechanics::kind(&item.definition), item.holding());
            match mechanics::kind(&item.definition) {
                Some("weapon") => {
                    loadout.other_weapons = true;
                }
                Some("shield") => {
                    loadout.shield = true;
                }
                _ => {}
            }
        }
    }
    loadout
}

fn weapon_options(
    data: &Value,
    [primary_names, alternate_names]: [&Value; 2],
    stats: &RuntimeStatistics,
    proficient: Option<bool>,
    styles: &Styles,
    held: WeaponLoadout,
) -> Vec<WeaponOption> {
    let Some(mode) = weapon_mode(data) else {
        return Vec::new();
    };
    let attack_style = if styles.archery && mode == "ranged" {
        2
    } else {
        0
    };
    let attack_adjustment = held.attack.saturating_add(attack_style);
    let extra_proficiency = match proficient {
        Some(true) => statistic(stats, "proficiency.bonus"),
        Some(false) => Some(0),
        None => None,
    };
    let rule = grip::requirement(data);
    let minimum = rule.map(|rule| rule.minimum(held.mounted));
    let needs_two = minimum.map_or_else(|| property(data, "two-handed"), |hands| hands == 2);
    let versatile =
        mode == "melee" && property(data, "versatile") && data["alternateDamage"].is_array();
    let other_weapon = if minimum.is_some() {
        held.other_hands.needs_attestation
    } else {
        held.other_weapons
    };
    let dueling = styles.dueling && mode == "melee" && !other_weapon && !needs_two;
    let two_hands = !held.other_weapons && !held.shield;
    let standard_available = minimum.map_or(!needs_two || two_hands, |hands| {
        held.other_hands
            .observed_minimum
            .saturating_add(usize::from(hands))
            <= 2
    });
    let variants = [
        (
            mode,
            "normal",
            &data["damage"],
            primary_names,
            if dueling { 2 } else { 0 },
            standard_available,
            minimum,
        ),
        (
            "melee",
            "twoHands",
            if versatile {
                &data["alternateDamage"]
            } else {
                &data["damage"]
            },
            if versatile {
                alternate_names
            } else {
                primary_names
            },
            0,
            if minimum.is_some() {
                held.other_hands.observed_minimum == 0
            } else {
                two_hands
            },
            minimum.map(|_| 2),
        ),
        (
            "thrown",
            "normal",
            &data["damage"],
            primary_names,
            if styles.thrown { 2 } else { 0 },
            minimum.is_none() || standard_available,
            minimum,
        ),
    ];
    let mut output = Vec::new();
    for ability in weapon_abilities(data) {
        let Some(modifier) = statistic(stats, &format!("ability.{ability}.modifier")) else {
            continue;
        };
        let attack_bonus = extra_proficiency
            .and_then(|bonus| modifier.checked_add(bonus)?.checked_add(attack_adjustment));
        for (index, (attack_mode, grip, parts, names, style, available, required_hands)) in
            variants.iter().enumerate()
        {
            let relevant = match index {
                0 => true,
                1 => versatile || (mode == "melee" && minimum == Some(1)),
                2 => mode == "melee" && property(data, "thrown"),
                _ => false,
            };
            if relevant {
                let damage = damage_with_modifier(
                    parts,
                    names,
                    modifier.saturating_add(held.damage).saturating_add(*style),
                );
                output.push(WeaponOption {
                    ability,
                    ability_modifier: modifier,
                    attack_mode,
                    grip,
                    attack_bonus,
                    damage,
                    available: *available,
                    required_hands: *required_hands,
                });
            }
        }
    }
    output
}

fn best_weapon_option(options: &[WeaponOption]) -> Option<&WeaponOption> {
    options
        .iter()
        .filter(|row| row.grip == "normal" && row.attack_mode != "thrown")
        .max_by_key(|row| row.ability_modifier)
}

fn weapon_proficiency(
    data: &Value,
    reference: Option<&EntryRef>,
    base: Option<&Mechanics>,
    trained: &BTreeSet<EntryRef>,
    categories: &BTreeSet<impl std::borrow::Borrow<str> + Ord>,
    mode: &str,
    report: &Value,
) -> Option<bool> {
    let known = reference.is_some_and(|pin| trained.contains(pin))
        || data["category"]
            .as_str()
            .is_some_and(|category| categories.contains(category))
        || base.is_some_and(|row| trained.contains(&row.reference()));
    if known {
        Some(true)
    } else if mode != "transcription" && report["stats"]["proficiencies"].is_array() {
        Some(false)
    } else {
        None
    }
}

#[derive(sqlx::FromRow)]
struct Mechanics {
    release_id: Uuid,
    pack_id: String,
    pack_version: String,
    revision: i32,
    entry_id: String,
    data: Value,
    damage_names: Value,
}

impl Mechanics {
    fn reference(&self) -> EntryRef {
        EntryRef {
            pack_id: self.pack_id.clone(),
            pack_version: self.pack_version.clone(),
            entry_id: self.entry_id.clone(),
            revision: self.revision,
        }
    }

    fn is_legacy_bow(&self) -> bool {
        matches!(
            (self.pack_id.as_str(), self.entry_id.as_str()),
            (
                "official.phb-2014",
                "weapon.phb-2014.longbow" | "weapon.phb-2014.shortbow"
            ) | (
                "official.phb-2024",
                "weapon.phb-2024.longbow" | "weapon.phb-2024.shortbow"
            )
        )
    }
}

pub(super) async fn candidates(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    references: &[SheetReference],
    inventory: &equipment::SheetItems,
) -> Result<Vec<Favorite>> {
    let pins: Vec<_> = references
        .iter()
        .filter(|p| {
            matches!(
                p.kind.as_str(),
                "weapon" | "spell" | "action" | "proficiency" | "damage-type"
            )
        })
        .collect();
    let (active_inventory, items) = equipment::combat_items(
        tx,
        campaign,
        actor,
        sheet.character_id,
        &sheet.state,
        &sheet.build,
        references,
        inventory,
    )
    .await?;
    let weapons: Vec<_> = items
        .iter()
        .filter(|item| {
            item.equipped && item.visible && mechanics::kind(&item.definition) == Some("weapon")
        })
        .collect();
    let mut keys: Vec<_> = pins
        .iter()
        .map(|p| (p.release_id, p.entry_id.as_str()))
        .collect();
    let inventory_keys: Vec<_> = weapons
        .iter()
        .flat_map(|item| weapon_pins(&item.definition))
        .collect();
    keys.extend(inventory_keys.iter().copied());
    if keys.is_empty() && weapons.is_empty() {
        return Ok(Vec::new());
    }
    let mechanics: Vec<Mechanics> = sqlx::query_as(include_str!("offense.sql"))
        .bind(campaign)
        .bind(actor.account_id)
        .bind(actor.is_dm)
        .bind(keys.iter().map(|(r, _)| *r).collect::<Vec<_>>())
        .bind(keys.iter().map(|(_, e)| *e).collect::<Vec<_>>())
        .bind(inventory_keys.iter().map(|(r, _)| *r).collect::<Vec<_>>())
        .bind(inventory_keys.iter().map(|(_, e)| *e).collect::<Vec<_>>())
        .fetch_all(&mut **tx)
        .await?;
    let data: BTreeMap<_, _> = mechanics
        .iter()
        .map(|m| ((m.release_id, m.entry_id.as_str()), m))
        .collect();
    let state = inventory.legacy_state(sheet.character_id, &sheet.state);
    let state = &state;
    let report = &sheet.report;
    let build = active_inventory.then(|| equipment::effective_build(&sheet.build, &items));
    let mut stats = runtime_statistics::project(
        &sheet.mode,
        build.as_ref().unwrap_or(&sheet.build),
        state,
        Some(report),
        references,
    );
    crate::platform::game::transformation::apply_statistics(&mut stats, state)?;
    if active_inventory {
        equipment::apply_statistics(
            &mut stats,
            &items,
            Some(report),
            &sheet.build,
            state,
            references,
        );
    }
    crate::platform::game::effects::apply_statistics(&mut stats, state, references)?;
    let acquired: BTreeSet<_> = rows(&state["references"])
        .filter_map(reference)
        .chain(
            rows(&report["grants"])
                .filter(|g| g["benefit"]["kind"] == "entry")
                .filter_map(|g| reference(&g["benefit"]["entry"])),
        )
        .chain(
            ["grantedSpells", "alwaysPreparedSpells"]
                .into_iter()
                .flat_map(|k| rows(&report[k]))
                .filter_map(|s| reference(&s["entry"])),
        )
        .collect();
    let owned: BTreeSet<_> = rows(&state["items"])
        .filter(|i| i["quantity"].as_u64().unwrap_or(0) > 0)
        .filter_map(|i| reference(&i["reference"]))
        .collect();
    let trained: BTreeSet<_> =
        super::rest_rules::rest_choice::permanent_training(state, report, references)
            .chain(super::rest_rules::rest_choice::temporary_training(
                state, report, references,
            ))
            .collect();
    let categories: BTreeSet<_> = pins
        .iter()
        .filter(|p| p.kind == "proficiency" && trained.contains(&key(p)))
        .filter_map(|p| data.get(&(p.release_id, p.entry_id.as_str())))
        .flat_map(|m| rows(&m.data["weaponCategories"]))
        .filter_map(Value::as_str)
        .collect();
    let mut favorites = BTreeMap::new();
    for p in &pins {
        let pin = key(p);
        let Some(m) = data.get(&(p.release_id, p.entry_id.as_str())) else {
            continue;
        };
        let damage = base_damage(&m.data, &m.damage_names);
        let kind = match p.kind.as_str() {
            "weapon"
                if owned.contains(&pin)
                    && !weapons
                        .iter()
                        .any(|item| item.reference().as_ref() == Some(&pin)) =>
            {
                "weapon"
            }
            "spell"
                if p.spell_level == Some(0) && acquired.contains(&pin) && !damage.is_empty() =>
            {
                "cantrip"
            }
            "action" if acquired.contains(&pin) && !damage.is_empty() => "trait",
            _ => continue,
        };
        // A feature that granted an offensive action owns the shortcut. Its damage is
        // read from the pinned action. If there are multiple actions, keep each distinct.
        let mut favorite_pin = *p;
        if kind == "trait" {
            let mut origins = rows(&report["grants"])
                .filter(|g| {
                    g["benefit"]["kind"] == "entry"
                        && reference(&g["benefit"]["entry"]).as_ref() == Some(&pin)
                })
                .filter_map(|g| reference(&g["source"]));
            if let Some(origin) = origins.next()
                && origins.next().is_none()
                && let Some(source) = references.iter().find(|r| {
                    matches!(r.kind.as_str(), "feature" | "trait" | "feat") && key(r) == origin
                })
            {
                let actions: BTreeSet<_> = rows(&report["grants"])
                    .filter(|grant| reference(&grant["source"]).as_ref() == Some(&origin))
                    .filter_map(|grant| reference(&grant["benefit"]["entry"]))
                    .filter(|entry| {
                        pins.iter()
                            .any(|row| row.kind == "action" && key(row) == *entry)
                    })
                    .collect();
                if actions.len() == 1 {
                    favorite_pin = source;
                }
            }
        }
        let attack_bonus = if kind == "weapon" && report["stats"]["proficiencies"].is_array() {
            weapon_bonus(
                &m.data,
                &stats,
                trained.contains(&pin)
                    || m.data["category"]
                        .as_str()
                        .is_some_and(|c| categories.contains(c)),
            )
        } else {
            None
        };
        let save_ability = m
            .data
            .pointer("/save/ability")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let casting_abilities: BTreeSet<_> = ["alwaysPreparedSpells", "grantedSpells"]
            .into_iter()
            .flat_map(|k| rows(&report[k]))
            .filter(|s| reference(&s["entry"]).as_ref() == Some(&pin))
            .filter_map(|s| reference(&s["class"]).or_else(|| reference(&s["source"])))
            .filter_map(|src| {
                references
                    .iter()
                    .find(|r| key(r) == src)?
                    .casting_ability
                    .as_deref()
            })
            .collect();
        let save_dc = if save_ability.is_some() && casting_abilities.len() == 1 {
            let ability = casting_abilities.first().unwrap();
            statistic(&stats, &format!("ability.{ability}.modifier"))
                .zip(statistic(&stats, "proficiency.bonus"))
                .and_then(|(a, b)| 8i32.checked_add(a)?.checked_add(b))
        } else {
            None
        };
        let id = format!("{kind}:{}", pin.key());
        favorites.entry(id.clone()).or_insert_with(|| Favorite {
            id,
            kind,
            name: favorite_pin.name.clone(),
            item_id: None,
            reference: Some(key(favorite_pin)),
            damage,
            attack_bonus,
            save_dc,
            save_ability,
        });
    }
    let styles = Styles::from_report(report);
    let hit_points = crate::platform::game::effects::exhaustion::hit_points(state).ok();
    let mounted = if weapons
        .iter()
        .any(|item| grip::profiled(mechanics::base_data(&item.definition)))
    {
        AbilityCombat::read(tx, campaign, sheet.character_id, actor, false)
            .await?
            .is_some_and(|combat| combat.mounted(None))
    } else {
        false
    };
    for item in weapons {
        let weapon = WeaponProjection::new(&item.definition, item.magic_available());
        let base = weapon.data;
        let reference = item.reference().filter(|_| item.visible_reference);
        let names = ["damage", "alternateDamage"].map(|field| {
            weapon
                .origin(field)
                .and_then(|pin| data.get(&pin))
                .map(|row| &row.damage_names)
                .unwrap_or(&Value::Null)
        });
        let base_source = weapon.base.and_then(|pin| data.get(&pin).copied());
        let legacy_bow = base_source.is_some_and(Mechanics::is_legacy_bow);
        let loadout = weapon_loadout(&items, item.id, legacy_bow, hit_points, &stats, mounted);
        let proficiency = if loadout.item_proficiency {
            Some(true)
        } else {
            weapon_proficiency(
                base,
                reference.as_ref(),
                base_source,
                &trained,
                &categories,
                &sheet.mode,
                report,
            )
        };
        let options = weapon_options(base, names, &stats, proficiency, &styles, loadout);
        let best = best_weapon_option(&options);
        let attack_bonus = best.and_then(|row| row.attack_bonus);
        let damage = best
            .map(|row| row.damage.clone())
            .unwrap_or_else(|| base_damage(base, names[0]));
        let id = if item.canonical {
            format!("weapon:{}", item.id)
        } else {
            reference
                .as_ref()
                .map(|r| format!("weapon:{}", r.key()))
                .unwrap_or_else(|| format!("weapon:{}", item.id))
        };
        favorites.insert(
            id.clone(),
            Favorite {
                id,
                kind: "weapon",
                name: item.name.clone(),
                item_id: Some(item.id),
                reference,
                damage,
                attack_bonus,
                save_dc: None,
                save_ability: None,
            },
        );
    }
    Ok(favorites.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn offense_reports_only_visible_typed_dice_and_fixed_damage() {
        let data = json!({"damage":[{"dice":{"count":2,"sides":6,"bonus":-1},"type":{"target":"cut"}},{"fixed":2,"type":{"target":"cut"}},{"fixed":8,"type":{"target":"secret"}}]});
        let damage = base_damage(&data, &json!({"cut":"Tagliente"}));
        assert_eq!(
            damage
                .iter()
                .map(|d| d.formula.as_str())
                .collect::<Vec<_>>(),
            ["2d6-1", "2"]
        );
    }
    #[test]
    fn offense_weapon_needs_known_attack_mode_and_effective_stat() {
        let mut stats = RuntimeStatistics::default();
        for (key, value) in [
            ("ability.str.modifier", -1.0),
            ("ability.dex.modifier", 3.0),
            ("proficiency.bonus", 2.0),
        ] {
            stats.values.insert(
                key.to_owned(),
                grimoria_compendium::builder::DerivedValue {
                    base: value,
                    value,
                    unit: None,
                    contributions: vec![],
                    override_value: None,
                },
            );
        }
        assert_eq!(
            weapon_bonus(&json!({"tags":["m"]}), &stats, false),
            Some(-1)
        );
        assert_eq!(
            weapon_bonus(
                &json!({"tags":["m"],"properties":[{"target":"rule.phb-2024.itemproperty-finesse"}]}),
                &stats,
                true
            ),
            Some(5)
        );
        assert_eq!(weapon_bonus(&json!({"rangeFeet":30}), &stats, true), None);
    }

    #[test]
    fn inherited_weapon_training_uses_the_exact_catalog_reference() {
        let base = Mechanics {
            release_id: Uuid::new_v4(),
            pack_id: "homebrew.atelier".into(),
            pack_version: "1.1.0".into(),
            entry_id: "weapon.atelier.bow".into(),
            revision: 2,
            data: Value::Null,
            damage_names: Value::Null,
        };
        let report = json!({"stats":{"proficiencies":[]}});
        let trained = |reference| {
            weapon_proficiency(
                &base.data,
                None,
                Some(&base),
                &BTreeSet::from([reference]),
                &BTreeSet::<String>::new(),
                "guided",
                &report,
            )
        };
        assert_eq!(trained(base.reference()), Some(true));
        for other in [
            EntryRef {
                pack_id: "homebrew.sister-pack".into(),
                ..base.reference()
            },
            EntryRef {
                pack_version: "1.0.0".into(),
                ..base.reference()
            },
            EntryRef {
                revision: 1,
                ..base.reference()
            },
        ] {
            assert_eq!(trained(other), Some(false));
        }
    }

    #[test]
    fn legacy_bow_fallback_is_scoped_to_the_pinned_base_pack() {
        for (pack, id, expected) in [
            ("official.phb-2014", "weapon.phb-2014.longbow", true),
            ("official.phb-2014", "weapon.phb-2014.shortbow", true),
            ("official.phb-2024", "weapon.phb-2024.longbow", true),
            ("official.phb-2024", "weapon.phb-2024.shortbow", true),
            ("official.phb-2024", "weapon.phb-2024.light-crossbow", false),
            ("official.phb-2014", "weapon.phb-2024.longbow", false),
            ("homebrew.atelier", "weapon.phb-2024.longbow", false),
        ] {
            let base = Mechanics {
                release_id: Uuid::new_v4(),
                pack_id: pack.into(),
                pack_version: "1.0.0".into(),
                revision: 1,
                entry_id: id.into(),
                data: Value::Null,
                damage_names: Value::Null,
            };
            assert_eq!(base.is_legacy_bow(), expected, "{pack}/{id}");
        }
    }

    #[test]
    fn finesse_versatile_and_style_damage_use_the_selected_ability_and_grip() {
        let mut stats = RuntimeStatistics::default();
        for (key, value) in [
            ("ability.str.modifier", 1.0),
            ("ability.dex.modifier", 4.0),
            ("proficiency.bonus", 3.0),
        ] {
            stats.values.insert(
                key.into(),
                grimoria_compendium::builder::DerivedValue {
                    base: value,
                    value,
                    unit: None,
                    contributions: Vec::new(),
                    override_value: None,
                },
            );
        }
        let data = json!({"tags":["m"],"properties":[{"target":"rule.phb-2024.itemproperty-finesse"},
            {"target":"rule.phb-2024.itemproperty-versatile"},{"target":"rule.phb-2024.itemproperty-thrown"}],
            "damage":[{"dice":{"count":1,"sides":8},"type":{"target":"cut"}}],
            "alternateDamage":[{"dice":{"count":1,"sides":10},"type":{"target":"cut"}}]});
        let styles = Styles {
            dueling: true,
            thrown: true,
            ..Styles::default()
        };
        let loadout = WeaponLoadout {
            attack: 1,
            damage: 1,
            other_weapons: false,
            shield: true,
            item_proficiency: false,
            mounted: false,
            other_hands: grip::OtherHands::default(),
        };
        let names = json!({"cut":"Tagliente"});
        let results = weapon_options(&data, [&names; 2], &stats, Some(true), &styles, loadout);
        let find = |ability, mode, grip| {
            results
                .iter()
                .find(|row| row.ability == ability && row.attack_mode == mode && row.grip == grip)
                .unwrap()
        };
        assert_eq!(find("str", "melee", "normal").attack_bonus, Some(5));
        assert_eq!(find("str", "melee", "normal").damage[0].formula, "1d8+4");
        let best = best_weapon_option(&results).unwrap();
        assert_eq!(best.ability, "dex");
        assert_eq!(best.attack_bonus, Some(8));
        assert_eq!(best.damage[0].formula, "1d8+7");
        let two_hands = find("dex", "melee", "twoHands");
        assert!(!two_hands.available);
        assert_eq!(two_hands.damage[0].formula, "1d10+5");
        assert_eq!(find("dex", "thrown", "normal").damage[0].formula, "1d8+7");
    }
}

pub(super) struct WeaponContext {
    pins: Vec<SheetReference>,
    stats: RuntimeStatistics,
    items: Vec<mechanics::CombatItem>,
    hit_points: Option<HitPoints>,
    trained: BTreeSet<EntryRef>,
    trained_categories: BTreeSet<String>,
    dependencies: Vec<Mechanics>,
    details: BTreeMap<(Uuid, String), Vec<DependencyDetail>>,
    mounted: bool,
}

#[derive(sqlx::FromRow)]
struct DependencyDetail {
    source_release: Uuid,
    source_entry: String,
    pack_id: String,
    pack_version: String,
    entry_id: String,
    revision: i32,
    name: String,
    description: String,
}

impl DependencyDetail {
    fn reference(&self) -> EntryRef {
        EntryRef {
            pack_id: self.pack_id.clone(),
            pack_version: self.pack_version.clone(),
            entry_id: self.entry_id.clone(),
            revision: self.revision,
        }
    }
}

fn weapon_base(definition: &Value) -> Option<(Uuid, &str)> {
    let rules = &definition["mechanics"];
    let release = rules
        .get("baseReleaseId")
        .or_else(|| rules.get("releaseId"))
        .and_then(Value::as_str)
        .and_then(|id| Uuid::parse_str(id).ok())?;
    let entry = rules["baseEntryId"].as_str().or_else(|| {
        definition
            .pointer("/reference/entryId")
            .and_then(Value::as_str)
    })?;
    Some((release, entry))
}

fn weapon_source(definition: &Value) -> Option<(Uuid, &str)> {
    let release = definition
        .pointer("/mechanics/releaseId")?
        .as_str()?
        .parse()
        .ok()?;
    let entry = definition.pointer("/reference/entryId")?.as_str()?;
    Some((release, entry))
}

fn weapon_pins(definition: &Value) -> impl Iterator<Item = (Uuid, &str)> {
    let base = weapon_base(definition);
    let overlay = definition["mechanics"]["weaponData"]
        .is_object()
        .then(|| weapon_source(definition))
        .flatten()
        .filter(|origin| Some(*origin) != base);
    [base, overlay].into_iter().flatten()
}

struct WeaponProjection<'a> {
    definition: &'a Value,
    data: &'a Value,
    base: Option<(Uuid, &'a str)>,
    overlay: bool,
}

impl<'a> WeaponProjection<'a> {
    fn new(definition: &'a Value, magic_available: bool) -> Self {
        let mechanics = &definition["mechanics"];
        let has_overlay = mechanics["weaponData"].is_object();
        let overlay = has_overlay && (mechanics["kind"] != "magic-item" || magic_available);
        let data = if has_overlay && !overlay {
            // An intrinsic magic profile may have no qualified mundane weapon.
            &mechanics["baseData"]
        } else {
            mechanics::base_data(definition)
        };
        Self {
            definition,
            data,
            base: weapon_base(definition),
            overlay,
        }
    }

    fn origin(&self, field: &str) -> Option<(Uuid, &'a str)> {
        if self.overlay
            && self.definition["mechanics"]["data"]["weaponProfile"]
                .get(field)
                .is_some()
        {
            weapon_source(self.definition)
        } else {
            self.base
        }
    }
}

pub(super) async fn inventory_weapon_context(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &crate::platform::game::inventory::Sheet,
    weapons: &[crate::platform::game::inventory::Item],
) -> Result<WeaponContext> {
    let pins = crate::platform::builder::storage::sheet_references(
        tx,
        campaign,
        actor.account_id,
        actor.is_dm,
        sheet.id,
    )
    .await?;
    let inventory = equipment::sheet_items(tx, campaign, sheet.id).await?;
    let (active, items) = equipment::combat_items(
        tx,
        campaign,
        actor,
        sheet.id,
        &sheet.state,
        &sheet.build,
        &pins,
        &inventory,
    )
    .await?;
    let build = active.then(|| equipment::effective_build(&sheet.build, &items));
    let mut stats = runtime_statistics::project(
        &sheet.mode,
        build.as_ref().unwrap_or(&sheet.build),
        &sheet.state,
        Some(&sheet.report),
        &pins,
    );
    crate::platform::game::transformation::apply_statistics(&mut stats, &sheet.state)?;
    if active {
        equipment::apply_statistics(
            &mut stats,
            &items,
            Some(&sheet.report),
            &sheet.build,
            &sheet.state,
            &pins,
        );
    }
    crate::platform::game::effects::apply_statistics(&mut stats, &sheet.state, &pins)?;
    let trained: BTreeSet<_> =
        super::rest_rules::rest_choice::permanent_training(&sheet.state, &sheet.report, &pins)
            .chain(super::rest_rules::rest_choice::temporary_training(
                &sheet.state,
                &sheet.report,
                &pins,
            ))
            .collect();
    let categories: Vec<_> = pins
        .iter()
        .filter(|pin| {
            pin.kind == "damage-type" || (pin.kind == "proficiency" && trained.contains(&key(pin)))
        })
        .collect();
    let mut releases: Vec<_> = categories.iter().map(|p| p.release_id).collect();
    let mut entry_ids: Vec<_> = categories.iter().map(|p| p.entry_id.as_str()).collect();
    let owned_keys: Vec<_> = weapons
        .iter()
        .filter(|item| mechanics::kind(&item.definition) == Some("weapon"))
        .flat_map(|item| weapon_pins(&item.definition))
        .collect();
    let own_releases: Vec<_> = owned_keys.iter().map(|(release, _)| *release).collect();
    let own_entries: Vec<_> = owned_keys.iter().map(|(_, entry)| *entry).collect();
    releases.extend(&own_releases);
    entry_ids.extend(&own_entries);
    let dependencies: Vec<Mechanics> = sqlx::query_as(include_str!("offense.sql"))
        .bind(campaign)
        .bind(actor.account_id)
        .bind(actor.is_dm)
        .bind(releases)
        .bind(entry_ids)
        .bind(&own_releases)
        .bind(&own_entries)
        .fetch_all(&mut **tx)
        .await?;
    let property_rows: Vec<DependencyDetail> =
        sqlx::query_as(include_str!("offense_dependencies.sql"))
            .bind(campaign)
            .bind(actor.account_id)
            .bind(actor.is_dm)
            .bind(own_releases)
            .bind(own_entries)
            .fetch_all(&mut **tx)
            .await?;
    let mut details = BTreeMap::<_, Vec<_>>::new();
    for row in property_rows {
        details
            .entry((row.source_release, row.source_entry.clone()))
            .or_default()
            .push(row);
    }
    let trained_categories: BTreeSet<_> = dependencies
        .iter()
        .flat_map(|m| rows(&m.data["weaponCategories"]))
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let mounted = if weapons
        .iter()
        .any(|item| grip::profiled(mechanics::base_data(&item.definition)))
    {
        AbilityCombat::read(tx, campaign, sheet.id, actor, false)
            .await?
            .is_some_and(|combat| combat.mounted(None))
    } else {
        false
    };
    Ok(WeaponContext {
        pins,
        stats,
        items,
        hit_points: crate::platform::game::effects::exhaustion::hit_points(&sheet.state).ok(),
        trained,
        trained_categories,
        dependencies,
        details,
        mounted,
    })
}

pub(super) fn inventory_weapon_details(
    sheet: &crate::platform::game::inventory::Sheet,
    item: &crate::platform::game::inventory::Item,
    context: &WeaponContext,
) -> Value {
    let WeaponContext {
        pins,
        stats,
        items,
        hit_points,
        trained,
        trained_categories,
        dependencies,
        details,
        mounted,
    } = context;
    let active = items
        .iter()
        .find(|row| row.id == item.id)
        .is_some_and(mechanics::CombatItem::active);
    let weapon = WeaponProjection::new(&item.definition, active);
    let data = weapon.data;
    let base = weapon.base;
    let reference = reference(&item.definition["reference"]);
    let dependency = |pin| {
        dependencies
            .iter()
            .find(|row| (row.release_id, row.entry_id.as_str()) == pin)
    };
    let base_source = base.and_then(dependency);
    let legacy_bow = base_source.is_some_and(Mechanics::is_legacy_bow);
    let loadout = weapon_loadout(items, item.id, legacy_bow, *hit_points, stats, *mounted);
    let allocation = items
        .iter()
        .find(|row| row.id == item.id)
        .and_then(mechanics::CombatItem::allocation_view);
    let proficiency = if loadout.item_proficiency {
        Some(true)
    } else {
        weapon_proficiency(
            data,
            reference.as_ref(),
            base_source,
            trained,
            trained_categories,
            &sheet.mode,
            &sheet.report,
        )
    };
    let names = ["damage", "alternateDamage"].map(|field| {
        weapon
            .origin(field)
            .and_then(dependency)
            .map(|row| &row.damage_names)
            .unwrap_or(&Value::Null)
    });
    let other_hands_unverified = loadout.other_hands.needs_attestation;
    let options = weapon_options(
        data,
        names,
        stats,
        proficiency,
        &Styles::from_report(&sheet.report),
        loadout,
    );
    let best = best_weapon_option(&options);
    let attack_bonus = best.and_then(|row| row.attack_bonus);
    let damage = best
        .map(|row| row.damage.clone())
        .unwrap_or_else(|| base_damage(data, names[0]));
    let reach_feet =
        (weapon_mode(data) == Some("melee")).then(|| if property(data, "reach") { 10 } else { 5 });
    let mastery = rows(&sheet.report["stats"]["weaponMasteries"])
        .find(|row| {
            self::reference(&row["entry"]).is_some_and(|r| {
                Some(&r) == reference.as_ref() || base.is_some_and(|(_, id)| r.entry_id == id)
            })
        })
        .and_then(|row| self::reference(&row["mastery"]))
        .and_then(|r| pins.iter().find(|pin| key(pin) == r));
    let mastery=mastery.map(|pin| {
        let reference=key(pin);
        let detail=base.and_then(|(release, entry)| details.get(&(release,entry.to_owned())))
            .and_then(|rows| rows.iter().find(|row| row.reference()==reference));
        serde_json::json!({"name":pin.name,"reference":reference,"description":detail.map(|row|row.description.as_str())})
    });
    let property_ids: BTreeSet<_> = rows(&data["properties"])
        .filter_map(|row| row["target"].as_str())
        .collect();
    let properties:Vec<_>=weapon.origin("properties")
        .and_then(|(release, entry)| details.get(&(release, entry.to_owned())))
        .into_iter().flatten().filter(|row|property_ids.contains(row.entry_id.as_str())).map(|row| {
        serde_json::json!({"name":row.name,"description":row.description,"reference":row.reference()})
    }).collect();
    let mut result = serde_json::json!({
        "abilities":weapon_abilities(data),"proficient":proficiency,
        "attackBonus":attack_bonus,"damage":damage,"properties":properties,
        "mastery":mastery,"reachFeet":reach_feet,"options":options,
        "rangeFeet":data["rangeFeet"],"longRangeFeet":data["longRangeFeet"],
        "allocation":allocation,
    });
    if let Some(rule) = grip::requirement(data) {
        result["gripRequirement"] = serde_json::json!(rule);
        result["gripAttackMode"] = serde_json::json!(weapon_mode(data));
        result["minimumHands"] = serde_json::json!(rule.minimum(*mounted));
        result["otherHandsUnverified"] = serde_json::json!(other_hands_unverified);
    }
    result
}
