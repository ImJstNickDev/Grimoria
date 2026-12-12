use grimoria_compendium::domain_schema::{references, validate_data};
use serde_json::json;

#[test]
fn a_manual_can_label_an_explicit_spell_group_as_known() {
    let mut definition = json!({"levels": [{"level": 1, "choices": [{
        "id": "lore", "min": 1, "max": 1, "step": "spells", "spellPurpose": "known",
        "options": [{"id":"spark", "entry":{"target":"spell.demo.spark"}}]
    }]}]});
    let issues = validate_data("class", &definition, "/data");
    assert!(issues.is_empty(), "{issues:?}");
    definition["levels"][0]["choices"][0]["spellPurpose"] = json!("automatic");
    assert!(!validate_data("class", &definition, "/data").is_empty());
}

#[test]
fn class_declares_spell_and_feat_selection_rules_with_typed_targets() {
    let mut class = json!({
        "levels": [{"level": 1}, {"level": 4, "featChoices": [{
            "id": "training", "categories": ["general"], "entries": [{"target": "feat.demo.knowledge"}]
        }]}],
        "spellcasting": {
            "ability": "int", "spellbook": {"target": "progression.demo.spellbook"},
            "cantrips": {"target": "progression.demo.tricks"},
            "prepared": {"target": "progression.demo.prepared"},
            "contribution": {"divisor": 3, "rounding": "down"},
            "list": {"class": {"target": "class.demo.scholar"}, "entries": [{"target": "spell.demo.neon"}]},
            "slots": [{"level": 1, "progression": {"target": "progression.demo.slots"}}]
        }
    });
    let errors = validate_data("class", &class, "/data");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(references(&class).len(), 7);

    class["spellcasting"]["prepared"]["target"] = json!("resource.demo.spells");
    let errors = validate_data("class", &class, "/data");
    assert!(
        errors
            .iter()
            .any(|e| e.path == "/data/spellcasting/prepared/target")
    );
}

#[test]
fn subclass_pact_uses_distinct_tracks_and_spell_slots_have_unique_levels() {
    let mut subclass = json!({
        "parent": {"target": "class.demo.scholar"},
        "levels": [{"level": 3}],
        "spellcasting": {
            "pact": {"count": {"target": "progression.demo.pacts"}, "level": {"target": "progression.demo.rank"}},
            "prepared": {"target": "progression.demo.prepared"}
        }
    });
    let errors = validate_data("subclass", &subclass, "/data");
    assert!(errors.is_empty(), "{errors:?}");
    subclass["spellcasting"]["slots"] = json!([
        {"level": 1, "progression": {"target": "progression.demo.pacts"}},
        {"level": 1, "progression": {"target": "progression.demo.rank"}}
    ]);
    assert!(!validate_data("subclass", &subclass, "/data").is_empty());
    subclass["spellcasting"]
        .as_object_mut()
        .unwrap()
        .remove("pact");
    assert!(!validate_data("subclass", &subclass, "/data").is_empty());
}

#[test]
fn cantrip_replacement_requires_a_typed_progression_and_list() {
    let legacy = json!({
        "cantrips": {"target": "progression.demo.cantrips"},
        "list": {"class": {"target": "class.demo.scholar"}}
    });
    let mut class = json!({"levels": [{"level": 1}], "spellcasting": legacy});
    assert!(validate_data("class", &class, "/data").is_empty());
    class["spellcasting"]["cantripReplacement"] = json!(true);
    assert!(validate_data("class", &class, "/data").is_empty());

    let mut definition = json!({
        "parent": {"target": "class.demo.keeper"},
        "levels": [{"level": 3}],
        "spellcasting": legacy
    });
    definition["spellcasting"]["cantripReplacement"] = json!(true);
    assert!(validate_data("subclass", &definition, "/data").is_empty());
    for required in ["cantrips", "list"] {
        let mut invalid = definition.clone();
        invalid["spellcasting"]
            .as_object_mut()
            .unwrap()
            .remove(required);
        assert!(
            validate_data("subclass", &invalid, "/data")
                .iter()
                .any(|error| {
                    error.path.starts_with("/data/spellcasting") && error.message.contains(required)
                })
        );
    }
    definition["spellcasting"]["cantripReplacement"] = json!(false);
    assert!(
        validate_data("subclass", &definition, "/data")
            .iter()
            .any(|error| { error.path == "/data/spellcasting/cantripReplacement" })
    );
}

#[test]
fn always_prepared_grants_require_spell_targets_and_class_owners() {
    let mut class = json!({"levels": [{"level": 1, "grants": [{
        "kind": "entry", "entry": {"target": "spell.demo.light"},
        "preparedFor": {"target": "class.demo.scholar"}
    }]}]});
    assert!(validate_data("class", &class, "/data").is_empty());
    let grant = &mut class["levels"][0]["grants"][0];
    grant["entry"]["target"] = json!("trait.demo.light");
    assert!(!validate_data("class", &class, "/data").is_empty());
    let grant = &mut class["levels"][0]["grants"][0];
    grant["entry"]["target"] = json!("spell.demo.light");
    grant["preparedFor"]["target"] = json!("spell.demo.light");
    assert!(!validate_data("class", &class, "/data").is_empty());
}

#[test]
fn resource_grants_accept_character_and_class_thresholds() {
    let mut definition = json!({"grants":[{
        "kind":"resource", "entry":{"target":"resource.demo.reserve"}, "amount":1,
        "minLevel":5
    }]});
    assert!(validate_data("feature", &definition, "/data").is_empty());
    definition["grants"][0]["class"] = json!({"target":"class.demo.scholar"});
    let errors = validate_data("feature", &definition, "/data");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(references(&definition).contains(&(
        "/grants/0/class/target".to_owned(),
        "class.demo.scholar".to_owned()
    )));

    for invalid in [json!(0), json!(21), json!(2.5)] {
        definition["grants"][0]["minLevel"] = invalid;
        assert!(!validate_data("feature", &definition, "/data").is_empty());
    }
    let grant = definition["grants"][0].as_object_mut().unwrap();
    grant.remove("minLevel");
    assert!(!validate_data("feature", &definition, "/data").is_empty());
    definition["grants"][0].as_object_mut().unwrap().remove("class");
    assert!(validate_data("feature", &definition, "/data").is_empty());
}

#[test]
fn school_repertoires_require_typed_tracks_and_ordered_exceptions() {
    let mut definition = json!({
        "parent": {"target": "class.demo.keeper"},
        "levels": [{"level": 3}],
        "spellcasting": {
            "cantrips": {"target": "progression.demo.cantrips"},
            "fixedCantrips": [{"target": "spell.demo.light"}],
            "known": {"target": "progression.demo.known"},
            "knownReplacement": true,
            "knownRepertoire": {
                "schools": ["abjuration", "evocation"],
                "unrestricted": [{"level": 3, "count": 1}, {"level": 8, "count": 1}]
            },
            "list": {"class": {"target": "class.demo.scholar"}},
            "slots": [{"level": 1, "progression": {"target": "progression.demo.slots"}}]
        }
    });
    let errors = validate_data("subclass", &definition, "/data");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(references(&definition).contains(&(
        "/spellcasting/fixedCantrips/0/target".to_owned(),
        "spell.demo.light".to_owned(),
    )));

    let repertoire = &mut definition["spellcasting"]["knownRepertoire"];
    repertoire["unrestricted"][1]["level"] = json!(3);
    let errors = validate_data("subclass", &definition, "/data");
    assert_eq!(
        errors[0].path,
        "/data/spellcasting/knownRepertoire/unrestricted/1/level"
    );
    definition["spellcasting"]["knownRepertoire"]["unrestricted"][1]["level"] = json!(8);
    definition["spellcasting"]["knownRepertoire"]["schools"][0] = json!("foreign");
    assert!(!validate_data("subclass", &definition, "/data").is_empty());
    definition["spellcasting"]["knownRepertoire"]["schools"][0] = json!("abjuration");
    definition["spellcasting"]
        .as_object_mut()
        .unwrap()
        .remove("known");
    assert!(!validate_data("subclass", &definition, "/data").is_empty());
}
