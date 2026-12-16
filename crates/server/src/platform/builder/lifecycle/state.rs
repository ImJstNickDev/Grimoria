//! Progression applies changes in capacity to the sheet's operational state.

use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::builder::{
    AppliedGrant, Benefit, BuilderInput, BuilderResult, DerivedResource, Diagnostic,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::{
    catalog::ResolvedCatalog,
    initial_state::{granted_inventory_row, resource_kind, resource_row},
};
use crate::platform::{Problem, Result};

pub(super) fn hit_point_change(
    before: &BuilderResult,
    after: &BuilderResult,
    build: &BuilderInput,
    catalog: &ResolvedCatalog,
    sheet_mode: &str,
    constitution: Option<i8>,
) -> std::result::Result<i64, Diagnostic> {
    if let (Some(previous), Some(next)) = (hit_points(before), hit_points(after)) {
        if constitution.is_some() {
            return Err(diagnostic(
                "/constitutionModifier",
                "constitution_modifier_calculated",
                "Il modificatore di Costituzione deriva dai punteggi già registrati.",
            ));
        }
        return Ok(next - previous);
    }
    let hit_die = || {
        build
            .classes
            .last()
            .and_then(|reference| catalog.find(reference))
            .and_then(|entry| entry.engine.data["hitDie"].as_str())
            .and_then(|die| die.strip_prefix('d'))
            .and_then(|sides| sides.parse::<i64>().ok())
            .filter(|sides| [4, 6, 8, 10, 12, 20].contains(sides))
    };
    if sheet_mode == "transcription"
        && let Some(sides) = hit_die()
    {
        let constitution = match constitution {
            None => {
                return Err(diagnostic(
                    "/constitutionModifier",
                    "constitution_modifier_required",
                    "Trascrivi il modificatore di Costituzione per questo passaggio di livello.",
                ));
            }
            Some(value @ -5..=10) => i64::from(value),
            Some(_) => {
                return Err(diagnostic(
                    "/constitutionModifier",
                    "invalid_constitution_modifier",
                    "Il modificatore di Costituzione deve essere compreso tra −5 e +10.",
                ));
            }
        };
        let level = build.classes.len() as u8;
        let roll = build
            .hp_rolls
            .get(&level)
            .map_or(sides / 2 + 1, |value| i64::from(*value));
        return Ok((roll + constitution).max(1));
    }
    Err(diagnostic(
        "/classes",
        "unavailable_hit_points",
        "I dati della classe non consentono di calcolare i punti ferita del nuovo livello.",
    ))
}

fn hit_points(result: &BuilderResult) -> Option<i64> {
    let value = result.stats.values.get("hp.maximum")?.value;
    (value.is_finite() && value.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&value))
        .then_some(value as i64)
}

fn diagnostic(path: &str, code: &str, message: &str) -> Diagnostic {
    Diagnostic::new(path, code, message)
}

pub(super) fn apply<'a>(
    mut state: Value,
    level: u8,
    hit_point_change: i64,
    before: &BuilderResult,
    after: &BuilderResult,
    catalog: &ResolvedCatalog,
    additions: impl Iterator<Item = &'a AppliedGrant>,
) -> Result<Value> {
    let hit_points = state.get_mut("hitPoints").ok_or_else(Problem::internal)?;
    let current = number(&hit_points["current"])?;
    let maximum = checked_total(number(&hit_points["maximum"])?, hit_point_change, 1)?;
    hit_points["maximum"] = json!(maximum);
    hit_points["current"] = json!(current.min(maximum));
    state["level"] = json!(level);
    apply_transcribed_ability_gains(&mut state, after);
    let resources = state
        .get_mut("resources")
        .and_then(Value::as_array_mut)
        .ok_or_else(Problem::internal)?;
    update_resources(
        resources,
        &before.stats.resources,
        &after.stats.resources,
        catalog,
    )?;
    for grant in additions {
        let Benefit::Entry { entry, quantity } = &grant.benefit else {
            continue;
        };
        let resolved = catalog.find(entry).ok_or_else(Problem::internal)?;
        match resolved.metadata.kind.as_str() {
            "item" | "equipment" | "weapon" | "armor" | "shield" | "magic-item" => {
                append_item(
                    &mut state,
                    granted_inventory_row(catalog, resolved, *quantity, grant)?,
                )?;
            }
            "currency" => {
                if let Some(coin) = after.standard_coins.get(entry) {
                    let coins = &mut state["coins"][coin.symbol()];
                    *coins = json!(
                        number(coins)?
                            .checked_add(*quantity)
                            .ok_or_else(Problem::internal)?
                    );
                } else {
                    append_item(
                        &mut state,
                        granted_inventory_row(catalog, resolved, *quantity, grant)?,
                    )?;
                }
            }
            _ => {}
        }
    }
    Ok(state)
}

fn apply_transcribed_ability_gains(state: &mut Value, evaluation: &BuilderResult) {
    let Some(scores) = state
        .get_mut("abilityScores")
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    for (field, ability) in [
        ("strength", "str"),
        ("dexterity", "dex"),
        ("constitution", "con"),
        ("intelligence", "int"),
        ("wisdom", "wis"),
        ("charisma", "cha"),
    ] {
        if let Some(value) = evaluation.stats.values.get(&format!("ability.{ability}"))
            && value.value.fract() == 0.0
            && (1.0..=30.0).contains(&value.value)
        {
            scores.insert(field.into(), json!(value.value as u8));
        }
    }
}

fn append_item(state: &mut Value, item: Value) -> Result<()> {
    state
        .get_mut("items")
        .and_then(Value::as_array_mut)
        .ok_or_else(Problem::internal)?
        .push(item);
    Ok(())
}

fn update_resources(
    resources: &mut Vec<Value>,
    before: &[DerivedResource],
    after: &[DerivedResource],
    catalog: &ResolvedCatalog,
) -> Result<()> {
    let before: BTreeMap<_, _> = before
        .iter()
        .map(|resource| (resource.key.as_str(), resource))
        .collect();
    let after: BTreeMap<_, _> = after
        .iter()
        .map(|resource| (resource.key.as_str(), resource))
        .collect();
    let keys: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
    for key in keys {
        let previous = before.get(key).copied();
        let next = after.get(key).copied();
        let prev_maximum = previous.map_or(0, |row| row.maximum);
        let next_maximum = next.map_or(0, |row| row.maximum);
        let difference = i64::try_from(i128::from(next_maximum) - i128::from(prev_maximum))
            .map_err(|_| Problem::internal())?;
        let previous_level = previous.and_then(|row| row.spell_level);
        let next_level = next.and_then(|row| row.spell_level);
        if difference == 0 && previous_level == next_level {
            continue;
        }
        let definition = next.or(previous).ok_or_else(Problem::internal)?;
        let manual_level = previous_level.or(next_level);
        let resource = resources.iter_mut().find(|row| {
            row["key"] == key
                || (row["key"].is_null()
                    && row["kind"] == resource_kind(definition)
                    && manual_level
                        .is_some_and(|level| row["slotLevel"].as_u64() == Some(u64::from(level))))
        });
        if let Some(row) = resource {
            let maximum = number(&row["maximum"])?;
            let spent = maximum.saturating_sub(number(&row["current"])?);
            let maximum = checked_total(maximum, difference, 0)?;
            row["key"] = json!(key);
            row["maximum"] = json!(maximum);
            row["current"] = json!(maximum.saturating_sub(spent));
            if let Some(level) = next_level {
                row["slotLevel"] = json!(level);
            }
        } else if let Some(next) = next
            && difference > 0
        {
            let maximum = checked_total(0, difference, 0)?;
            let mut row = resource_row(catalog, next, Uuid::new_v4(), maximum);
            row["maximum"] = json!(maximum);
            resources.push(row);
        }
    }
    Ok(())
}

fn number(value: &Value) -> Result<u64> {
    value.as_u64().ok_or_else(Problem::internal)
}

fn checked_total(value: u64, change: i64, minimum: u32) -> Result<u64> {
    let total = (i128::from(value) + i128::from(change)).max(i128::from(minimum));
    let total = u32::try_from(total)
        .map_err(|_| Problem::bad("Il nuovo totale supera il valore massimo supportato."))?;
    Ok(u64::from(total))
}
