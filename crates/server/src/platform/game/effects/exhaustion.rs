use grimoria_compendium::{
    builder::{EntryRef, ModifierOperation},
    hit_points::HitPoints,
    rests::RestEdition,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

use super::{Effect, EffectInput, Problem, Result, Tx, decode_effects, sheet_references};
use uuid::Uuid;
mod causes;
use causes::{Attribution, Causes};
pub(super) use causes::{Cause, Exposure};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Exhaustion {
    pub(super) level: u8,
    pub(super) edition: RestEdition,
    #[serde(default, skip_serializing_if = "Causes::is_empty")]
    causes: Causes,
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
        Ok(Self {
            level,
            edition,
            causes: Causes::default(),
        })
    }

    pub(super) fn view_causes(self) -> Option<Value> {
        (!self.causes.is_empty()).then(|| self.causes.view())
    }

    pub(super) fn has_locked_cause(self) -> bool {
        self.causes.has_locked()
    }

    pub(super) fn add_cause(&mut self, cause: Cause, gain: u8) {
        let added = gain.min(6u8.saturating_sub(self.level));
        if added > 0 {
            let slot = self.causes.slot(cause).get_or_insert(Attribution {
                levels: 0,
                locked_levels: 0,
            });
            slot.levels += added;
            slot.locked_levels += added;
            self.level += added;
        }
    }

    pub(super) fn resolve_cause(&mut self, cause: Cause) -> Result<()> {
        if !self
            .causes
            .slot(cause)
            .is_some_and(|entry| entry.locked_levels > 0)
        {
            return Err(Problem::conflict(
                "Questa causa di Esaurimento non è in attesa di risoluzione.",
            ));
        }
        if cause == Cause::Suffocation {
            let removed = self
                .causes
                .slot(cause)
                .take()
                .expect("located locked cause");
            self.level -= removed.levels;
        } else {
            for entry in Cause::ALL.into_iter().filter(|entry| {
                *entry == cause
                    || (self.edition == RestEdition::Legacy && *entry != Cause::Suffocation)
            }) {
                if let Some(attribution) = self.causes.slot(entry) {
                    attribution.locked_levels = 0;
                }
            }
        }
        Ok(())
    }

    pub(super) fn preserve_attribution(&mut self, previous: Exhaustion) -> Result<()> {
        if !previous.causes.is_empty()
            && (self.edition != previous.edition || self.level < previous.causes.levels())
        {
            return Err(Problem::conflict(
                "La correzione deve conservare i livelli attribuiti e la loro edizione.",
            ));
        }
        self.causes = previous.causes;
        Ok(())
    }

    fn recover_one(&mut self) {
        if self.level > self.causes.levels() {
            self.level -= 1;
            return;
        }
        for cause in Cause::ALL {
            let slot = self.causes.slot(cause);
            if let Some(entry) = slot
                && entry.levels > entry.locked_levels
            {
                entry.levels -= 1;
                self.level -= 1;
                if entry.levels == 0 {
                    *slot = None;
                }
                return;
            }
        }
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

pub(super) async fn has_cause_immunity(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    owner: Uuid,
    character: Uuid,
    cause: Cause,
) -> Result<bool> {
    let report: Option<Value> = sqlx::query_scalar(
        "SELECT evaluation->'grants' FROM grimoria.character_sheets WHERE (campaign_id,character_id)=($1,$2)",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?;
    let acquired: BTreeSet<EntryRef> = report
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|grant| grant["benefit"]["kind"] == "entry")
        .filter_map(|grant| serde_json::from_value(grant["benefit"]["entry"].clone()).ok())
        .collect();
    if acquired.is_empty() {
        return Ok(false);
    }
    let pins = sheet_references(tx, campaign, owner, false, character).await?;
    let (release_ids, entry_ids): (Vec<_>, Vec<_>) = pins
        .into_iter()
        .filter(|pin| matches!(pin.kind.as_str(), "trait" | "feature" | "feat" | "option"))
        .filter_map(|pin| {
            let source = EntryRef {
                pack_id: pin.pack_id,
                pack_version: pin.pack_version,
                entry_id: pin.entry_id,
                revision: pin.revision,
            };
            acquired
                .contains(&source)
                .then_some((pin.release_id, source.entry_id))
        })
        .unzip();
    if entry_ids.is_empty() {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM unnest($1::uuid[],$2::text[]) p(release_id,entry_id)
          JOIN grimoria.catalog_entry_details e USING(release_id,entry_id)
          WHERE (e.entry#>'{data,exhaustionCauseImmunity}') @> $3::jsonb)",
    )
    .bind(release_ids)
    .bind(entry_ids)
    .bind(json!({"version":1,"causes":[cause]}))
    .fetch_one(&mut **tx)
    .await?)
}

pub(super) fn record_cause(
    effects: &mut Vec<Effect>,
    effect_id: Option<Uuid>,
    reference: Option<EntryRef>,
    exposure: Exposure,
    total: Option<i32>,
) -> Result<(Option<Effect>, Option<Effect>)> {
    match (effect_id, reference) {
        (Some(id), None) => {
            let current = effects
                .iter_mut()
                .find(|row| row.id == id && row.exhaustion.is_some())
                .ok_or_else(Problem::missing)?;
            let previous = current.clone();
            let value = current
                .exhaustion
                .as_mut()
                .expect("located typed exhaustion");
            let (cause, gain) = exposure.gain(value.edition, value.level, total)?;
            value.add_cause(cause, gain);
            Ok((Some(previous), Some(current.clone())))
        }
        (None, Some(reference)) => {
            if effects.iter().any(|effect| effect.exhaustion.is_some()) {
                return Err(Problem::conflict(
                    "Usa l’effetto di Esaurimento già presente.",
                ));
            }
            let current = active(effects).map_or(0, |value| value.level);
            let edition = edition(&reference)
                .ok_or_else(|| Problem::bad("Scegli una fonte di Esaurimento qualificata."))?;
            let (cause, gain) = exposure.gain(edition, current, total)?;
            if gain == 0 {
                return Ok((None, None));
            }
            let mut effect = EffectInput {
                name: String::new(),
                description: String::new(),
                reference: Some(reference),
                concentration: false,
                concentration_id: None,
                modifiers: Vec::new(),
                condition: None,
                exhaustion_level: Some(1),
                whole_target_inside: None,
            }
            .effect(Uuid::new_v4())?;
            let value = effect
                .exhaustion
                .as_mut()
                .expect("created typed exhaustion");
            value.level = current;
            value.add_cause(cause, gain);
            effects.push(effect.clone());
            Ok((None, Some(effect)))
        }
        _ => Err(Problem::bad(
            "Indica l’Esaurimento già presente oppure la fonte da applicare.",
        )),
    }
}

pub(super) fn resolve_cause(
    effects: &mut Vec<Effect>,
    effect_id: Uuid,
    cause: Cause,
) -> Result<(Effect, Option<Effect>)> {
    let index = effects
        .iter()
        .position(|row| row.id == effect_id && row.exhaustion.is_some())
        .ok_or_else(Problem::missing)?;
    let previous = effects[index].clone();
    let value = effects[index]
        .exhaustion
        .as_mut()
        .expect("located typed exhaustion");
    value.resolve_cause(cause)?;
    if value.level == 0 {
        effects.remove(index);
        Ok((previous, None))
    } else {
        Ok((previous, Some(effects[index].clone())))
    }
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
                            causes: Causes::default(),
                        },
                    )
                })
        })
}

pub(in crate::platform) fn level(state: &Value) -> Result<Option<u8>> {
    Ok(active(&decode_effects(state.get("effects"))?).map(|exhaustion| exhaustion.level))
}

pub(in crate::platform) fn rest_attestations(state: &Value) -> Result<(bool, bool)> {
    let Some(value) = active(&decode_effects(state.get("effects"))?) else {
        return Ok((false, false));
    };
    let blocked = value.level > 0 && value.level <= value.causes.locked_levels();
    Ok((value.edition == RestEdition::Legacy && !blocked, blocked))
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
    value.recover_one();
    if value.level == 0 {
        effects.remove(index);
    }
    *rows = json!(effects);
    Ok(())
}

pub(in crate::platform) fn recover_at_resurrection(state: &mut Value) -> Result<()> {
    let mut effects = decode_effects(state.get("effects"))?;
    if let Some(index) = effects
        .iter()
        .position(|effect| effect.exhaustion.is_some())
    {
        let value = effects[index]
            .exhaustion
            .as_mut()
            .expect("located typed exhaustion");
        value.recover_one();
        if value.level == 0 {
            effects.remove(index);
        }
        state["effects"] = json!(effects);
    }
    Ok(())
}

pub(in crate::platform) fn maximum(base: u32, effects: Option<&Value>) -> Result<u32> {
    let effects = decode_effects(effects)?;
    let base = super::rest_reduction::maximum(base, &effects);
    let halved = active(&effects).is_some_and(Exhaustion::halves_maximum);
    Ok(if halved && base > 0 {
        (base / 2).max(1)
    } else {
        base
    })
}

/// Storage preserves the original maximum. All health operations and readers
/// use the effective maximum, so a rest or correction can lift the restriction
/// without guessing at the original score.
pub(in crate::platform) fn hit_points(state: &Value) -> Result<HitPoints> {
    let mut points: HitPoints =
        serde_json::from_value(state["hitPoints"].clone()).map_err(|_| Problem::internal())?;
    if crate::platform::game::transformation::object::is_effective(state) {
        return Ok(points);
    }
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
