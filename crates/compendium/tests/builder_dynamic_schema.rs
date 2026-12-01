use grimoria_compendium::domain_schema::{references, validate_data};
use serde_json::json;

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
