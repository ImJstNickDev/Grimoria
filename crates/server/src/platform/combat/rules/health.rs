#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creature_assisted_damage_reuses_typed_subtotals_and_temporary_hp() {
        let mut creature = json!({"hp":20,"maxHp":30,"temporaryHp":2,
            "hpRules":{"mode":"assisted","defenses":[{"type":"fire","kind":"resistance","applicability":"always"}]}});
        let payload = json!({"kind":"damage","basis":"original","parts":[
            {"type":"fire","amount":3},{"type":"fire","amount":3},{"type":"cold","amount":4} ]});
        let operation = decode(payload.clone()).unwrap();
        let preview = preview(&creature, &operation, 4).unwrap();
        assert_eq!(preview["resolution"]["after"]["current"], 15);
        assert_eq!(preview["requiresConfirmation"], true);
        assert!(apply(&mut creature, &operation).is_err());
        assert_eq!(creature["hp"], 20);
        let confirmed = decode(
            json!({"kind":"damage","basis":"original","confirmAssisted":true,
            "parts":payload["parts"]}),
        )
        .unwrap();
        apply(&mut creature, &confirmed).unwrap();
        assert_eq!(creature["hp"], 15);
        assert_eq!(creature["temporaryHp"], 0);
    }

    #[test]
    fn creature_compendium_damage_and_condition_references_stay_typed() {
        let mut creature = json!({"hp":20,"maxHp":30,"statBlock":{"defenses":{
            "resistances":[{"target":"damage-type.phb-2024.damagetype-fire"},{"target":"damage-type.phb-2014.damagetype-fire"}],
            "immunities":[{"target":"condition.phb-2024.condition-poisoned"}, {"target":"damage-type.phb-2024.damagetype-acid"}],
            "vulnerabilities":[{"target":"damage-type.phb-2024.damagetype-cold"}]
        }}});
        assert!(condition_immunity(&creature, "poisoned"));
        assert_eq!(rules(&creature).unwrap().defenses.len(), 3);
        let operation = decode(json!({"kind":"damage","basis":"original","parts":[
            {"type":"fire","amount":4},{"type":"poison","amount":1},{"type":"acid","amount":19},{"type":"cold","amount":2}
        ]})).unwrap();
        apply(&mut creature, &operation).unwrap();
        assert_eq!(creature["hp"], 13);
    }
}

use std::collections::BTreeMap;

use grimoria_compendium::hit_points::{DamageType, DefenseKind, HitPoints};
use serde_json::{Value, json};

use crate::platform::{
    Problem, Result,
    game::{
        effects,
        hp::{DefenseInput, Operation, Rules},
        transformation::creature,
    },
};

pub(super) fn decode(value: Value) -> Result<Operation> {
    let operation =
        serde_json::from_value(value).map_err(|_| Problem::bad("Operazione PF non valida."))?;
    if matches!(
        operation,
        Operation::DeathSave { .. } | Operation::CorrectDeathSaves { .. }
    ) {
        return Err(Problem::bad(
            "Per i tiri contro morte usa la scheda del personaggio.",
        ));
    }
    Ok(operation)
}

pub(super) fn points(participant: &Value) -> Result<HitPoints> {
    if !participant["characterId"].is_null() {
        return Err(Problem::bad(
            "Modifica i punti ferita dalla scheda del personaggio.",
        ));
    }
    let current = participant["hp"]
        .as_u64()
        .and_then(|points| points.try_into().ok());
    let maximum = participant["maxHp"]
        .as_u64()
        .and_then(|points| points.try_into().ok());
    let (current, maximum) = current.zip(maximum).ok_or_else(Problem::internal)?;
    let temporary = participant["temporaryHp"]
        .as_u64()
        .unwrap_or_default()
        .try_into()
        .map_err(|_| Problem::internal())?;
    Ok(HitPoints {
        current,
        maximum,
        temporary,
    })
}

pub(super) fn rules(participant: &Value) -> Result<Rules> {
    if let Some(rules) = participant.get("hpRules") {
        return serde_json::from_value(rules.clone()).map_err(|_| Problem::internal());
    }
    let block = participant["statBlock"]
        .get("statBlock")
        .unwrap_or(&participant["statBlock"]);
    let mut qualifications = BTreeMap::new();
    for (field, kind) in [
        ("resistances", DefenseKind::Resistance),
        ("immunities", DefenseKind::Immunity),
        ("vulnerabilities", DefenseKind::Vulnerability),
    ] {
        for entry in block["defenses"][field].as_array().into_iter().flatten() {
            let Some(damage_type) = entry["target"].as_str().and_then(damage_type) else {
                continue;
            };
            let conditional = entry.as_object().is_some_and(|fields| fields.len() > 1);
            let previously_conditional = qualifications
                .entry((kind, damage_type))
                .or_insert(conditional);
            *previously_conditional &= conditional;
        }
    }
    let defenses = qualifications
        .into_iter()
        .map(|((kind, damage_type), conditional)| {
            DefenseInput::typed(kind, damage_type, conditional)
        })
        .collect();
    Ok(Rules {
        mode: Default::default(),
        defenses,
    })
}

fn damage_type(reference: &str) -> Option<DamageType> {
    let slug = reference
        .strip_prefix("damage-type.")?
        .split_once('.')?
        .1
        .strip_prefix("damagetype-")?;
    serde_json::from_value(json!(slug)).ok()
}

pub(super) fn condition_immunity(participant: &Value, condition: &str) -> bool {
    let block = participant["statBlock"]
        .get("statBlock")
        .unwrap_or(&participant["statBlock"]);
    block["defenses"]["immunities"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|entry| {
            entry["target"].as_str().is_some_and(|target| {
                target.starts_with("condition.")
                    && target
                        .split('.')
                        .next_back()
                        .and_then(|code| code.strip_prefix("condition-"))
                        == Some(condition)
            })
        })
}

pub(super) fn preview(participant: &Value, operation: &Operation, revision: i32) -> Result<Value> {
    let before = points(participant)?;
    let rules = rules(participant)?;
    let qualified = effects::damage_defenses(participant.get("ruleEffects"))?;
    let blocked = matches!(operation, Operation::Heal { .. })
        && effects::prevents_healing(participant.get("ruleEffects"))?;
    let mut resolution = operation.resolve(before, &rules, &qualified, blocked)?;
    if let Some(resolution) = &mut resolution {
        creature::after_health_change(participant, resolution, operation.replaces_temporary())?;
    }
    Ok(json!({"revision":revision,"resolution":resolution,
        "requiresConfirmation":operation.needs_confirmation(rules.mode)}))
}

pub(super) fn apply(participant: &mut Value, operation: &Operation) -> Result<Value> {
    let before = points(participant)?;
    let rules = rules(participant)?;
    let qualified = effects::damage_defenses(participant.get("ruleEffects"))?;
    if operation.needs_confirmation(rules.mode) && !operation.confirmed() {
        return Err(Problem::conflict(
            "Conferma l’esito assistito prima di applicarlo.",
        ));
    }
    let blocked = matches!(operation, Operation::Heal { .. })
        && effects::prevents_healing(participant.get("ruleEffects"))?;
    let mut resolution = operation.resolve(before, &rules, &qualified, blocked)?;
    let mut ended = false;
    if let Some(resolution) = &mut resolution {
        let change =
            creature::after_health_change(participant, resolution, operation.replaces_temporary())?;
        ended = change.ended;
        creature::persist_health_change(participant, resolution, change)?;
    }
    if let Operation::ConfigureRules { mode, defenses } = operation {
        participant["hpRules"] = json!(Rules {
            mode: *mode,
            defenses: defenses.clone()
        });
    }
    let (before, mut after) = operation.history(rules.mode, resolution.as_ref());
    if ended {
        after["transformationEnded"] = json!(true);
    }
    Ok(json!({"operation":operation.kind(), "before":before, "after":after}))
}
