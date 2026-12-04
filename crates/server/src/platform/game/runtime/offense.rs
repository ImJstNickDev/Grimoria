//! Read-only combat references. Ownership is independent of permission to browse a catalog entry.
use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::builder::{EntryRef, RuntimeStatistics};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use super::{LockedSheet, resources::rows};
use crate::platform::{
    Result,
    builder::{runtime_statistics, storage::SheetReference},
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
    pub reference: EntryRef,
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
    rows(&data["damage"])
        .filter_map(|part| {
            let damage_type = names
                .get(part.pointer("/type/target")?.as_str()?)?
                .as_str()?
                .to_owned();
            let formula = if let Some(fixed) = part["fixed"].as_u64() {
                fixed.to_string()
            } else {
                let dice = &part["dice"];
                let mut formula =
                    format!("{}d{}", dice["count"].as_u64()?, dice["sides"].as_u64()?);
                if let Some(bonus) = dice["bonus"].as_i64().filter(|v| *v != 0) {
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

fn weapon_bonus(data: &Value, stats: &RuntimeStatistics, proficiency: bool) -> Option<i32> {
    // Pack weapon tags identify melee/ranged. Range alone is ambiguous for thrown weapons.
    let tags: BTreeSet<_> = rows(&data["tags"]).filter_map(Value::as_str).collect();
    let melee = tags.contains("m") || tags.contains("melee");
    let ranged = tags.contains("r") || tags.contains("ranged");
    let ability = match (melee, ranged) {
        (true, false) => "str",
        (false, true) => "dex",
        _ => return None,
    };
    let mut modifier = statistic(stats, &format!("ability.{ability}.modifier"))?;
    if rows(&data["properties"])
        .filter_map(|p| p["target"].as_str())
        .any(|p| {
            matches!(
                p,
                "rule.phb-2024.itemproperty-finesse" | "rule.phb-2014.itemproperty-finesse"
            )
        })
    {
        modifier = statistic(stats, "ability.dex.modifier")?
            .max(statistic(stats, "ability.str.modifier")?);
    }
    if proficiency {
        modifier.checked_add(statistic(stats, "proficiency.bonus")?)
    } else {
        Some(modifier)
    }
}

#[derive(sqlx::FromRow)]
struct Mechanics {
    release_id: Uuid,
    entry_id: String,
    data: Value,
    damage_names: Value,
}

pub(super) async fn candidates(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &LockedSheet,
    references: &[SheetReference],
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
    if pins.is_empty() {
        return Ok(Vec::new());
    }
    let mechanics: Vec<Mechanics> = sqlx::query_as(include_str!("offense.sql"))
        .bind(campaign)
        .bind(actor.account_id)
        .bind(actor.is_dm)
        .bind(pins.iter().map(|p| p.release_id).collect::<Vec<_>>())
        .bind(pins.iter().map(|p| p.entry_id.as_str()).collect::<Vec<_>>())
        .fetch_all(&mut **tx)
        .await?;
    let data: BTreeMap<_, _> = mechanics
        .iter()
        .map(|m| ((m.release_id, m.entry_id.as_str()), m))
        .collect();
    let state = &sheet.state;
    let report = &sheet.report;
    let stats =
        runtime_statistics::project(&sheet.mode, &sheet.build, state, Some(report), references);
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
    let trained: BTreeSet<_> = rows(&report["stats"]["proficiencies"])
        .filter_map(|p| reference(&p["entry"]))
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
            "weapon" if owned.contains(&pin) => "weapon",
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
            reference: key(favorite_pin),
            damage,
            attack_bonus,
            save_dc,
            save_ability,
        });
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
}
