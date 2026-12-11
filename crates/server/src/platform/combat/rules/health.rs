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
    fn temporary_health_expires_only_while_the_timed_award_owns_it() {
        use super::super::super::creature_actions::{TEMPORARY_DURATION, on_start};

        let timed = json!({"hp":20,"maxHp":30,"temporaryHp":8,TEMPORARY_DURATION:true});
        let damage =
            decode(json!({"kind":"damage","basis":"final","parts":[{"type":"force","amount":3}]}))
                .unwrap();
        let mut unchanged_source = timed.clone();
        apply(&mut unchanged_source, &damage).unwrap();
        assert_eq!(unchanged_source["temporaryHp"], 5);
        on_start(&mut unchanged_source).unwrap();
        assert_eq!(unchanged_source["temporaryHp"], 0);

        let mut same_value_replacement = timed;
        let replace = Operation::GrantTemporary {
            amount: 8,
            replace: true,
        };
        apply(&mut same_value_replacement, &replace).unwrap();
        on_start(&mut same_value_replacement).unwrap();
        assert_eq!(same_value_replacement["temporaryHp"], 8);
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

    #[test]
    fn creature_qualified_damage_depends_on_attested_attack() {
        let creature = json!({"hp":20,"maxHp":20,"temporaryHp":2,"statBlock":{"defenses":{
            "resistances":[{"target":"damage-type.phb-2014.damagetype-slashing","qualifier":"nonmagicalAttack"}],
            "immunities":[{"target":"damage-type.phb-2014.damagetype-poison"}]
        }}});
        let parts = json!([
            {"type":"slashing","amount":3},
            {"type":"slashing","amount":4},
            {"type":"poison","amount":10},
        ]);
        let original = json!({"kind":"damage","basis":"original","parts":parts});
        let unresolved = decode(original.clone()).unwrap();
        assert!(preview(&creature, &unresolved, 5).is_err());
        for (provenance, final_amount, hit_points) in [
            (json!({"attackSource":"meleeWeapon","magical":false}), 3, 19),
            (json!({"attackSource":"meleeWeapon","magical":true}), 7, 15),
            (json!({"attackSource":"notAttack","magical":false}), 7, 15),
        ] {
            let mut input = original.clone();
            input["provenance"] = provenance;
            let operation = decode(input).unwrap();
            let shown = preview(&creature, &operation, 5).unwrap();
            assert_eq!(shown["resolution"]["parts"][0]["finalAmount"], final_amount);
            assert_eq!(shown["resolution"]["parts"][1]["finalAmount"], 0);
            assert_eq!(shown["resolution"]["absorbedTemporary"], 2);
            let mut changed = creature.clone();
            apply(&mut changed, &operation).unwrap();
            assert_eq!(changed["hp"], hit_points);
            assert_eq!(changed["temporaryHp"], 0);
        }
        let final_damage = decode(json!({"kind":"damage","basis":"final","parts":parts})).unwrap();
        let shown = preview(&creature, &final_damage, 5).unwrap();
        assert_eq!(shown["resolution"]["totalDamage"], 17);
        assert_eq!(shown["resolution"]["after"]["current"], 5);

        let mut assisted = creature.clone();
        let configure = decode(json!({"kind":"configureRules","mode":"assisted",
            "defenses":[{"type":"slashing","kind":"resistance","applicability":"table"},
               {"type":"poison","kind":"immunity","applicability":"always"}]}))
        .unwrap();
        apply(&mut assisted, &configure).unwrap();
        let mut input = original;
        input["provenance"] = json!({"attackSource":"meleeWeapon","magical":false});
        let operation = decode(input.clone()).unwrap();
        assert_eq!(
            preview(&assisted, &operation, 5).unwrap()["requiresConfirmation"],
            true
        );
        assert!(apply(&mut assisted, &operation).is_err());
        input["confirmAssisted"] = json!(true);
        apply(&mut assisted, &decode(input).unwrap()).unwrap();
        assert_eq!(assisted["hp"], 19);
    }

    #[test]
    fn contextual_defenses_use_explicit_false_and_preserve_unknown() {
        let creature = json!({"hp":20,"maxHp":20,"temporaryHp":2,"statBlock":{"defenses":{
            "resistances":[
                {"target":"damage-type.phb-2014.damagetype-slashing","qualifier":"nonmagicalAttackWithoutSilver"},
                {"target":"damage-type.phb-2014.damagetype-piercing","qualifier":"nonmagicalAttackWithoutAdamantine"},
                {"target":"damage-type.phb-2014.damagetype-piercing","qualifier":"nonmagicalAttackInDimLightOrDarkness"},
                {"target":"damage-type.phb-2014.damagetype-cold","qualifier":"targetInDimLightOrDarkness"},
                {"target":"damage-type.phb-2014.damagetype-fire"}
            ],
            "immunities":[{"target":"damage-type.phb-2014.damagetype-bludgeoning","qualifier":"nonmagical"}]
        }}});
        let outcome = |damage_type: &str, provenance: Value| {
            let operation = decode(
                json!({"kind":"damage","basis":"original","provenance":provenance,
                "parts":[{"type":damage_type,"amount":7}]}),
            )
            .unwrap();
            preview(&creature, &operation, 5)
                .ok()
                .and_then(|view| view["resolution"]["totalDamage"].as_u64())
        };
        let weapon = json!({"attackSource":"meleeWeapon","magical":false});
        assert_eq!(outcome("slashing", weapon.clone()), None);
        assert_eq!(outcome("slashing", json!({"silvered":true})), Some(7));
        assert_eq!(
            outcome(
                "slashing",
                json!({"attackSource":"meleeWeapon","magical":false,"silvered":false})
            ),
            Some(3)
        );
        assert_eq!(
            outcome(
                "piercing",
                json!({"attackSource":"meleeWeapon","magical":false,"adamantine":true})
            ),
            None
        );
        assert_eq!(
            outcome(
                "piercing",
                json!({"attackSource":"meleeWeapon","magical":false,"adamantine":true,"targetLight":"bright"})
            ),
            Some(7)
        );
        assert_eq!(
            outcome(
                "piercing",
                json!({"attackSource":"meleeWeapon","magical":false,"adamantine":true,"targetLight":"dim"})
            ),
            Some(3)
        );
        let area = json!({"attackSource":"notAttack","magical":false,"targetLight":"darkness"});
        assert_eq!(outcome("piercing", area.clone()), Some(7));
        assert_eq!(outcome("cold", area.clone()), Some(3));
        assert_eq!(outcome("bludgeoning", area), Some(0));
        assert_eq!(
            outcome("bludgeoning", json!({"attackSource":"notAttack"})),
            None
        );
        assert_eq!(
            outcome("bludgeoning", json!({"attackSource":"spellAttack"})),
            Some(7)
        );
        assert_eq!(outcome("fire", json!({})), Some(3));
    }
}

use std::collections::BTreeMap;

use grimoria_compendium::hit_points::{Applicability, DamageType, Defense, DefenseKind, HitPoints};
use serde_json::{Value, json};

use crate::platform::{
    Problem, Result,
    game::{
        effects,
        hp::{DamageProvenance, DefenseInput, Operation, Rules},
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
    damage_rules(participant, None)
}

fn damage_rules(participant: &Value, provenance: Option<&DamageProvenance>) -> Result<Rules> {
    let configured = participant
        .get("hpRules")
        .map(|value| serde_json::from_value::<Rules>(value.clone()))
        .transpose()
        .map_err(|_| Problem::internal())?;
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
            let qualifier = entry["qualifier"].as_str();
            let applies = if let Some(qualifier) = qualifier {
                provenance.and_then(|source| source.applies_to(qualifier))
            } else if entry.as_object().is_some_and(|fields| fields.len() == 1) {
                Some(true)
            } else {
                None
            };
            let (previous, all_qualified) = qualifications
                .entry((kind, damage_type))
                .or_insert((Some(false), true));
            *previous = match (*previous, applies) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            };
            *all_qualified &= qualifier.is_some();
        }
    }
    if let Some(mut rules) = configured {
        rules.defenses.retain_mut(|input| {
            let defense = Defense::from(*input);
            let resolved = defense.damage_type.and_then(|damage_type| {
                qualifications
                    .get(&(defense.kind, damage_type))
                    .map(|scoped| (damage_type, *scoped))
            });
            if defense.applicability == Applicability::Unknown
                && let Some((damage_type, (Some(applies), true))) = resolved
            {
                if applies {
                    *input = DefenseInput::typed(defense.kind, damage_type, false);
                }
                return applies;
            }
            true
        });
        return Ok(rules);
    }
    let defenses = qualifications
        .into_iter()
        .filter_map(|((kind, damage_type), (applies, _))| {
            (applies != Some(false))
                .then(|| DefenseInput::typed(kind, damage_type, applies.is_none()))
        })
        .collect();
    Ok(Rules {
        mode: Default::default(),
        defenses,
    })
}

pub(in crate::platform::combat) fn unconditional_resistances(block: &Value) -> Vec<DamageType> {
    block["defenses"]["resistances"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| entry.as_object().is_some_and(|fields| fields.len() == 1))
        .filter_map(|entry| damage_type(entry["target"].as_str()?))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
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

fn phase_transition(
    participant: &Value,
    operation: &Operation,
    before: HitPoints,
    resolution: &mut Option<grimoria_compendium::hit_points::Resolution>,
) -> Result<Option<Value>> {
    if matches!(operation, Operation::Damage { .. })
        && let Some(result) = resolution
        && let Some(transition) = super::super::creature_actions::phase_at_zero(
            participant,
            before.current,
            result.after.current,
            result.after.maximum,
        )?
    {
        result.after.current = transition["restoredHp"]
            .as_u64()
            .and_then(|value| value.try_into().ok())
            .ok_or_else(Problem::internal)?;
        return Ok(Some(transition));
    }
    Ok(None)
}

/// A form resolves damage against its own hit points first. Damage carried
/// into the restored body can trigger that body's phase independently.
fn apply_resolution(
    participant: &mut Value,
    operation: &Operation,
    before: HitPoints,
    resolution: &mut Option<grimoria_compendium::hit_points::Resolution>,
) -> Result<(bool, Option<Value>)> {
    let mut phase = None;
    if let Some(result) = resolution.as_ref()
        && !creature::temporary_exhausts_form(participant, result)?
    {
        phase = phase_transition(participant, operation, before, resolution)?;
    }
    let Some(result) = resolution else {
        return Ok((false, phase));
    };
    let change =
        creature::after_health_change(participant, result, operation.replaces_temporary())?;
    let ended = change.ended;
    let original_before = change
        .life_resolution
        .as_ref()
        .map(|original| original.before);
    creature::persist_health_change(participant, result, change)?;
    if phase.is_none() && ended {
        phase = phase_transition(
            participant,
            operation,
            original_before.unwrap_or(before),
            resolution,
        )?;
        if let Some(transition) = &phase {
            participant["hp"] = transition["restoredHp"].clone();
        }
    }
    if let Some(transition) = &phase {
        super::super::creature_actions::start_phase(participant, transition)?;
    }
    Ok((ended, phase))
}

pub(super) fn preview(participant: &Value, operation: &Operation, revision: i32) -> Result<Value> {
    let before = points(participant)?;
    let rules = damage_rules(participant, operation.defense_provenance())?;
    let qualified = effects::damage_defenses(participant.get("ruleEffects"))?;
    let blocked = matches!(operation, Operation::Heal { .. })
        && effects::prevents_healing(participant.get("ruleEffects"))?;
    let mut resolution = operation.resolve(before, &rules, &qualified, blocked)?;
    let (_, phase) =
        apply_resolution(&mut participant.clone(), operation, before, &mut resolution)?;
    Ok(
        json!({"revision":revision,"resolution":resolution,"phase":phase,
        "requiresConfirmation":operation.needs_confirmation(rules.mode)}),
    )
}

pub(super) fn apply(participant: &mut Value, operation: &Operation) -> Result<Value> {
    let before = points(participant)?;
    let rules = damage_rules(participant, operation.defense_provenance())?;
    let qualified = effects::damage_defenses(participant.get("ruleEffects"))?;
    if operation.needs_confirmation(rules.mode) && !operation.confirmed() {
        return Err(Problem::conflict(
            "Conferma l’esito assistito prima di applicarlo.",
        ));
    }
    let blocked = matches!(operation, Operation::Heal { .. })
        && effects::prevents_healing(participant.get("ruleEffects"))?;
    let mut resolution = operation.resolve(before, &rules, &qualified, blocked)?;
    let (ended, phase) = apply_resolution(participant, operation, before, &mut resolution)?;
    if operation.replaces_temporary() || participant["temporaryHp"] == 0 {
        super::super::creature_actions::clear_temporary_duration(participant);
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
    if let Some(phase) = phase {
        after["phase"] = phase;
    }
    Ok(json!({"operation":operation.kind(), "before":before, "after":after}))
}
