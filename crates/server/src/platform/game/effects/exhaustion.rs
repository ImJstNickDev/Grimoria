use grimoria_compendium::{
    builder::{EntryRef, ModifierOperation},
    hit_points::HitPoints,
    rests::RestEdition,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Effect, Problem, Result, decode_effects};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Exhaustion {
    pub(super) level: u8,
    pub(super) edition: RestEdition,
}

pub(super) fn edition(reference: &EntryRef) -> Option<RestEdition> {
    if reference.legacy_revision()? != 1 {
        return None;
    }
    match (reference.pack_id.as_str(), reference.entry_id.as_str()) {
        ("official.phb-2014", "condition.phb-2014.condition-exhaustion") => {
            Some(RestEdition::Legacy)
        }
        ("official.phb-2024", "condition.phb-2024.condition-exhaustion") => {
            Some(RestEdition::Revised)
        }
        _ => None,
    }
}

impl Exhaustion {
    pub(super) fn declared(reference: Option<&EntryRef>, level: u8) -> Result<Self> {
        let edition = reference
            .and_then(edition)
            .ok_or_else(|| Problem::bad("Scegli una fonte di Esaurimento qualificata."))?;
        if !(1..=6).contains(&level) {
            return Err(Problem::bad("Indica un livello di Esaurimento fra 1 e 6."));
        }
        Ok(Self { level, edition })
    }

    fn halves_maximum(self) -> bool {
        self.edition == RestEdition::Legacy && self.level >= 4
    }

    pub(super) fn rounds_down(self, key: &str) -> bool {
        self.edition == RestEdition::Legacy
            && ((key == "hp.maximum" && self.halves_maximum())
                || (key.starts_with("movement.") && self.level >= 2))
    }

    pub(super) fn adjust(self, key: &str) -> Option<(ModifierOperation, f64)> {
        use ModifierOperation::{Add, Disadvantage, Maximum, Multiply};
        let check =
            key == "initiative" || key.starts_with("skill.") || key.starts_with("check.ability.");
        let save = key.starts_with("saving-throw.");
        let attack = key == "roll.attack";
        match self.edition {
            RestEdition::Legacy if key.starts_with("movement.") && self.level >= 5 => {
                Some((Maximum, 0.0))
            }
            RestEdition::Legacy if key.starts_with("movement.") && self.level >= 2 => {
                Some((Multiply, 0.5))
            }
            RestEdition::Legacy if key == "hp.maximum" && self.halves_maximum() => {
                Some((Multiply, 0.5))
            }
            RestEdition::Legacy if check || ((save || attack) && self.level >= 3) => {
                Some((Disadvantage, 0.0))
            }
            RestEdition::Revised if key.starts_with("movement.") => {
                Some((Add, -5.0 * f64::from(self.level)))
            }
            RestEdition::Revised if check || save || attack => {
                Some((Add, -2.0 * f64::from(self.level)))
            }
            _ => None,
        }
    }
}

pub(super) fn active(effects: &[Effect]) -> Option<Exhaustion> {
    active_with_effect(effects).map(|(_, value)| value)
}

pub(super) fn active_with_effect(effects: &[Effect]) -> Option<(uuid::Uuid, Exhaustion)> {
    effects
        .iter()
        .find_map(|effect| effect.exhaustion.map(|value| (effect.id, value)))
        .or_else(|| {
            effects
                .iter()
                .find(|effect| {
                    effect
                        .lifecycle
                        .as_ref()
                        .is_some_and(super::lifecycle::Lifecycle::exhaustion_floor_one)
                })
                .map(|effect| {
                    (
                        effect.id,
                        Exhaustion {
                            level: 1,
                            edition: RestEdition::Revised,
                        },
                    )
                })
        })
}

pub(in crate::platform) fn level(state: &Value) -> Result<Option<u8>> {
    Ok(active(&decode_effects(state.get("effects"))?).map(|exhaustion| exhaustion.level))
}

pub(in crate::platform) fn needs_sustenance(state: &Value) -> Result<bool> {
    Ok(active(&decode_effects(state.get("effects"))?)
        .is_some_and(|value| value.edition == RestEdition::Legacy))
}

pub(in crate::platform) fn recover(state: &mut Value, sustenance_confirmed: bool) -> Result<()> {
    let restrictions = super::recovery_restrictions(state)?;
    if restrictions.no_long_rest_healing_or_exhaustion && level(state)?.is_some() {
        return Ok(());
    }
    let Some(rows) = state.get_mut("effects") else {
        return Ok(());
    };
    let mut effects = decode_effects(Some(rows))?;
    let Some(index) = effects
        .iter()
        .position(|effect| effect.exhaustion.is_some())
    else {
        return Ok(());
    };
    let value = effects[index]
        .exhaustion
        .as_mut()
        .expect("located typed exhaustion");
    if value.edition == RestEdition::Legacy && !sustenance_confirmed {
        return Ok(());
    }
    if value.level == 1 && restrictions.exhaustion_floor_one {
        return Ok(());
    }
    value.level = value.level.saturating_sub(1);
    if value.level == 0 {
        effects.remove(index);
    }
    *rows = json!(effects);
    Ok(())
}

pub(in crate::platform) fn recover_at_resurrection(
    state: &mut Value,
    corrected_level: Option<u8>,
) -> Result<()> {
    let mut effects = decode_effects(state.get("effects"))?;
    let existing = effects
        .iter()
        .enumerate()
        .find_map(|(index, effect)| effect.exhaustion.map(|value| (index, value)));
    let (index, old) = match (existing, corrected_level) {
        (
            Some(
                existing @ (
                    _,
                    Exhaustion {
                        edition: RestEdition::Legacy,
                        ..
                    },
                ),
            ),
            None,
        ) => existing,
        (
            Some(
                existing @ (
                    _,
                    Exhaustion {
                        edition: RestEdition::Revised,
                        level: 6,
                    },
                ),
            ),
            Some(0..=5),
        ) => existing,
        (
            Some((
                _,
                Exhaustion {
                    edition: RestEdition::Revised,
                    level: 6,
                },
            )),
            _,
        ) => {
            return Err(Problem::conflict(
                "Indica il livello di Esaurimento 2024 dopo la correzione dichiarata al tavolo.",
            ));
        }
        (_, Some(_)) => {
            return Err(Problem::bad(
                "La correzione contestuale si applica al livello fatale 2024.",
            ));
        }
        _ => return Ok(()),
    };
    let next = corrected_level.unwrap_or_else(|| old.level.saturating_sub(1));
    if next == 0 {
        effects.remove(index);
    } else {
        effects[index].exhaustion = Some(Exhaustion { level: next, ..old });
    }
    state["effects"] = json!(effects);
    Ok(())
}

pub(in crate::platform) fn fatal_revised(effects: Option<&Value>) -> Result<bool> {
    Ok(active(&decode_effects(effects)?)
        .is_some_and(|value| value.level == 6 && value.edition == RestEdition::Revised))
}

pub(in crate::platform) fn maximum(base: u32, effects: Option<&Value>) -> Result<u32> {
    let halved = active(&decode_effects(effects)?).is_some_and(Exhaustion::halves_maximum);
    Ok(if halved { (base / 2).max(1) } else { base })
}

/// Storage preserves the original maximum. All health operations and readers
/// use the effective maximum, so a rest or correction can lift the restriction
/// without guessing at the original score.
pub(in crate::platform) fn hit_points(state: &Value) -> Result<HitPoints> {
    let mut points: HitPoints =
        serde_json::from_value(state["hitPoints"].clone()).map_err(|_| Problem::internal())?;
    points.maximum = maximum(points.maximum, state.get("effects"))?;
    points.current = points.current.min(points.maximum);
    Ok(points)
}

pub(in crate::platform) fn project_hit_points(state: &mut Value) -> Result<()> {
    if state.get("effects").is_some() && state.get("hitPoints").is_some() {
        let points = hit_points(state)?;
        state["hitPoints"]["current"] = json!(points.current);
        state["hitPoints"]["maximum"] = json!(points.maximum);
    }
    Ok(())
}
