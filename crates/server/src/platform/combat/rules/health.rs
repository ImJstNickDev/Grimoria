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
        assert_eq!(rules(&creature).unwrap().defenses.len(), 3);
        let operation = decode(json!({"kind":"damage","basis":"original","parts":[
            {"type":"fire","amount":4},{"type":"poison","amount":1},{"type":"acid","amount":19},{"type":"cold","amount":2}
        ]})).unwrap();
        apply(&mut creature, &operation).unwrap();
        assert_eq!(creature["hp"], 13);
    }

    #[test]
    fn observed_defense_effect_requires_the_operational_release_and_revision() {
        let entry = "spell.stained-glass.saffron-veil";
        let release = uuid::Uuid::from_u128(2);
        let mut rows = json!([{
            "id":uuid::Uuid::from_u128(1),
            "reference":{"packId":"demo.stained-glass","packVersion":"1.0.0",
                         "entryId":entry,"revision":1},
            "operational":true
        }]);
        let state = |rows: &Value, id, revision| {
            effects::combat::Effects::read(Some(rows))
                .unwrap()
                .operational_entry_active(id, entry, revision)
        };
        assert_eq!(state(&rows, release, 1), None);
        rows[0]["sourceReleaseId"] = json!(release);
        assert_eq!(state(&rows, uuid::Uuid::from_u128(9), 1), None);
        assert_eq!(state(&rows, release, 2), None);
        assert_eq!(state(&rows, release, 1), Some(true));
        rows[0]["suppressedBy"] = json!([uuid::Uuid::from_u128(3)]);
        assert_eq!(state(&rows, release, 1), Some(false));
        rows[0]["operational"] = json!(false);
        assert_eq!(state(&rows, release, 1), None);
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

use super::Tx;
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
    if crate::platform::game::transformation::object::is_effective(participant) {
        return Ok(crate::platform::game::transformation::object::damage_rules(
            configured.map_or_else(Default::default, |rules| rules.mode),
        ));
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

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ConditionImmunity {
    Applies,
    DoesNotApply,
    Unresolved,
}

#[derive(Clone, Copy, Default)]
pub(super) enum ConditionEvidence<'a> {
    #[default]
    Unspecified,
    EffectState(&'a str, bool),
    RoleSource {
        role: &'a str,
        source_has_role: bool,
        target_has_role: bool,
    },
}

impl ConditionEvidence<'_> {
    pub(super) fn is_supplied(self) -> bool {
        !matches!(self, Self::Unspecified)
    }

    fn applies_to(self, predicate: &Value) -> bool {
        match self {
            Self::EffectState(target, _) => {
                predicate["kind"] == "whileEffectActive" && predicate["effect"]["target"] == target
            }
            Self::RoleSource { role, .. } => {
                predicate["kind"] == "exceptRoleSource" && predicate["role"] == role
            }
            Self::Unspecified => false,
        }
    }
}

pub(super) async fn condition_immunity(
    tx: &mut Tx<'_>,
    participant: &Value,
    condition: &str,
    evidence: ConditionEvidence<'_>,
) -> Result<ConditionImmunity> {
    let block = participant["statBlock"]
        .get("statBlock")
        .unwrap_or(&participant["statBlock"]);
    let matching = block["defenses"]["immunities"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, entry)| {
            entry["target"].as_str().is_some_and(|target| {
                target.starts_with("condition.")
                    && target
                        .split('.')
                        .next_back()
                        .and_then(|code| code.strip_prefix("condition-"))
                        == Some(condition)
            })
        });
    if evidence.is_supplied()
        && !matching
            .clone()
            .any(|(_, entry)| evidence.applies_to(&entry["predicate"]))
    {
        return Err(Problem::bad(
            "L’attestazione non riguarda una difesa della condizione selezionata.",
        ));
    }
    if matching
        .clone()
        .any(|(_, entry)| entry.as_object().is_some_and(|fields| fields.len() == 1))
    {
        return Ok(ConditionImmunity::Applies);
    }
    let mut unresolved = false;
    for (index, entry) in matching {
        let predicate = &entry["predicate"];
        let applies = match predicate["kind"].as_str() {
            Some("whileEffectActive") => {
                let binding = defense_effect_binding(tx, participant, index, entry).await?;
                if let Some((release, entry_id, revision)) = binding {
                    let effects = effects::combat::Effects::read(participant.get("ruleEffects"))?;
                    let observed = effects.operational_entry_active(release, &entry_id, revision);
                    let attested = match evidence {
                        ConditionEvidence::EffectState(target, active) if target == entry_id => {
                            Some(active)
                        }
                        _ => None,
                    };
                    if observed
                        .zip(attested)
                        .is_some_and(|(left, right)| left != right)
                    {
                        return Err(Problem::bad(
                            "L’attestazione contraddice lo stato osservato dell’effetto.",
                        ));
                    }
                    observed.or(attested)
                } else {
                    None
                }
            }
            Some("exceptRoleSource") => match evidence {
                ConditionEvidence::RoleSource {
                    role,
                    source_has_role,
                    target_has_role,
                } if predicate["role"] == role => {
                    if target_has_role && predicate["distinctFromTarget"] == true {
                        return Err(Problem::bad(
                            "Il partecipante che ricopre il ruolo deve essere distinto dal bersaglio.",
                        ));
                    }
                    Some(!source_has_role)
                }
                _ => None,
            },
            _ => None,
        };
        match applies {
            Some(true) => return Ok(ConditionImmunity::Applies),
            Some(false) => {}
            None => unresolved = true,
        }
    }
    Ok(if unresolved {
        ConditionImmunity::Unresolved
    } else {
        ConditionImmunity::DoesNotApply
    })
}

async fn defense_effect_binding(
    tx: &mut Tx<'_>,
    participant: &Value,
    index: usize,
    entry: &Value,
) -> Result<Option<(uuid::Uuid, String, i32)>> {
    let Ok(source) =
        serde_json::from_value::<super::super::model::Reference>(participant["reference"].clone())
    else {
        return Ok(None);
    };
    let index = index.to_string();
    let edge = format!("/statBlock/defenses/immunities/{index}/predicate/effect/target");
    Ok(sqlx::query_as(
        "SELECT effect.release_id,effect.entry_id,effect.revision
         FROM grimoria.catalog_relations link
         JOIN grimoria.catalog_entries source ON (source.release_id,source.entry_id)=(link.release_id,link.entry_id)
         JOIN grimoria.catalog_entries effect ON (effect.release_id,effect.entry_id)=(link.target_release_id,link.target_entry_id)
         WHERE (source.release_id,source.entry_id,source.revision,link.kind)=($1,$2,$3,$4)
           AND source.entry #> ARRAY['data','statBlock','defenses','immunities',$5] = $6
           AND link.target_entry_id=$7 AND effect.kind IN ('spell','effect')",
    ).bind(source.release_id).bind(source.entry_id).bind(source.revision).bind(edge)
        .bind(index).bind(entry).bind(entry["predicate"]["effect"]["target"].as_str()).fetch_optional(&mut **tx).await?)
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

fn validate_object_operation(participant: &Value, operation: &Operation) -> Result<()> {
    if crate::platform::game::transformation::object::is_effective(participant)
        && !matches!(operation, Operation::Damage { .. })
    {
        return Err(Problem::conflict(
            "Registra il danno al profilo dell’oggetto.",
        ));
    }
    Ok(())
}

pub(super) fn preview(participant: &Value, operation: &Operation, revision: i32) -> Result<Value> {
    validate_object_operation(participant, operation)?;
    let before = points(participant)?;
    let rules = damage_rules(participant, operation.defense_provenance())?;
    let qualified = if crate::platform::game::transformation::object::is_effective(participant) {
        Vec::new()
    } else {
        effects::damage_defenses(participant.get("ruleEffects"))?
    };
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
    validate_object_operation(participant, operation)?;
    let before = points(participant)?;
    let rules = damage_rules(participant, operation.defense_provenance())?;
    let object_body = crate::platform::game::transformation::object::is_effective(participant);
    let qualified = if object_body {
        Vec::new()
    } else {
        effects::damage_defenses(participant.get("ruleEffects"))?
    };
    if operation.needs_confirmation(rules.mode) && !operation.confirmed() {
        return Err(Problem::conflict(
            "Conferma l’esito assistito prima di applicarlo.",
        ));
    }
    let blocked = matches!(operation, Operation::Heal { .. })
        && effects::prevents_healing(participant.get("ruleEffects"))?;
    let mut resolution = operation.resolve(before, &rules, &qualified, blocked)?;
    let (ended, phase) = apply_resolution(participant, operation, before, &mut resolution)?;
    if !object_body && (operation.replaces_temporary() || participant["temporaryHp"] == 0) {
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
