use std::collections::BTreeMap;

use grimoria_compendium::{
    builder::{BuilderInput, CatalogEntry, EntryRef, evaluate},
    domain_schema::validate_data,
};
use serde_json::{Value, json};

fn entry(id: &str, data: Value) -> CatalogEntry {
    CatalogEntry {
        reference: EntryRef {
            pack_id: "demo.core".into(),
            pack_version: "1.1.0".into(),
            entry_id: id.into(),
            revision: 3,
        },
        kind: id.split('.').next().unwrap().into(),
        edition: "system".into(),
        name: id.rsplit('.').next().unwrap().into(),
        data,
        relations: Vec::new(),
        dependencies: BTreeMap::new(),
        homebrew: false,
        selectable: true,
        operational: Default::default(),
    }
}

fn choice<'a>(result: &'a Value, suffix: &str) -> &'a Value {
    result["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"].as_str().unwrap().ends_with(suffix))
        .unwrap()
}

#[test]
fn origin_choices_are_classified_with_no_class_selected() {
    let species = entry(
        "species.demo.drifter",
        json!({"choices": [{
            "id":"heritage", "label":"Generic label", "min":1, "max":1,
            "options":[{"id":"shore", "entry":{"target":"lineage.demo.shore"}}]
        }]}),
    );
    let lineage = entry(
        "lineage.demo.shore",
        json!({"traits":[{"target":"trait.demo.tides"}], "choices":[{
            "id":"words", "label":"Generic label", "min":1, "max":1,
            "options":[{"id":"island", "grants":[{"kind":"proficiency", "entry":{"target":"language.demo.island"}}]}]
        }]}),
    );
    let trait_entry = entry(
        "trait.demo.tides",
        json!({"choices":[{
            "id":"tide", "label":"Generic label", "min":1, "max":1, "step":"options",
            "options":[
                {"id":"first", "grants":[{"kind":"rule", "description":"First effect"}]},
                {"id":"second", "grants":[{"kind":"rule", "description":"Second effect"}]},
                {"id":"third", "grants":[{"kind":"rule", "description":"Third effect"}]},
                {"id":"fourth", "entry":{"target":"option.demo.fourth"}}
            ]
        }]}),
    );
    let background = entry(
        "background.demo.reader",
        json!({"choices":[{
        "id":"retelling", "label":"Generic label", "min":0, "max":1, "step":"options",
        "options":[{"id":"interpreter", "entry":{"target":"option.demo.interpreter"}}]
    }], "abilityOptions":[{"abilities":["int","wis"], "choose":1, "increase":1}]}),
    );
    let fourth = entry("option.demo.fourth", json!({}));
    let mut interpreter = entry("option.demo.interpreter", json!({}));
    interpreter.reference.pack_id = "demo.homebrew".into();
    let mut background = background;
    background
        .dependencies
        .insert("demo.homebrew".into(), "1.1.0".into());
    let mut input = BuilderInput {
        species: Some(species.reference.clone()),
        background: Some(background.reference.clone()),
        ..Default::default()
    };
    let catalog = [
        species,
        lineage,
        trait_entry,
        background,
        fourth.clone(),
        interpreter.clone(),
        entry("language.demo.island", json!({})),
    ];
    let result = serde_json::to_value(evaluate(&catalog, &input)).unwrap();
    let heritage = choice(&result, "/heritage");
    assert_eq!(heritage["step"], "species");
    assert_eq!(heritage["lineage"], true);
    assert_eq!(choice(&result, "/ability-increase-1")["step"], "abilities");
    let specialty = choice(&result, "/retelling");
    assert_eq!(specialty["step"], "options");
    assert_eq!(specialty["min"], 0);
    assert_eq!(
        specialty["options"][0]["entry"],
        json!(interpreter.reference)
    );

    let heritage_id = heritage["id"].as_str().unwrap();
    input
        .choices
        .insert(heritage_id.into(), vec!["shore".into()]);
    let result = serde_json::to_value(evaluate(&catalog, &input)).unwrap();
    assert_eq!(result["retainedChoices"][heritage_id], json!(["shore"]));
    let words = choice(&result, "/words");
    assert_eq!(words["step"], "proficiencies");
    assert!(words.get("lineage").is_none());
    assert_eq!(words["parentChoiceId"], heritage_id);
    assert_eq!(words["parentOptionId"], "shore");
    let tides = choice(&result, "/tide");
    assert_eq!(tides["step"], "options");
    assert_eq!(tides["options"].as_array().unwrap().len(), 4);
    assert_eq!(
        tides["options"][0]["benefits"],
        json!([{"kind":"rule","description":"First effect"}])
    );
    assert_eq!(tides["options"][3]["entry"], json!(fourth.reference));

    input.classes = vec![entry("class.demo.unavailable", json!({})).reference];
    let result = serde_json::to_value(evaluate(&catalog, &input)).unwrap();
    assert_eq!(result["retainedChoices"][heritage_id], json!(["shore"]));
    assert_eq!(choice(&result, "/words")["step"], "proficiencies");
}

#[test]
fn lineage_classification_survives_catalog_filtering_without_exposing_hidden_options() {
    let species = entry(
        "species.demo.drifter",
        json!({"choices": [
            {"id":"branch", "label":"Generic label", "min":1, "max":1,
             "options":[{"id":"private-branch", "entry":{"target":"lineage.demo.hidden"}}]},
            {"id":"grant", "min":0, "max":1,
             "options":[{"id":"grant", "grants":[
                 {"kind":"entry", "entry":{"target":"lineage.demo.shore"}},
                 {"kind":"entry", "entry":{"target":"spell.demo.tide"}}
             ]}]},
            {"id":"explicit", "min":0, "max":1, "step":"options",
             "options":[{"id":"trial", "entry":{"target":"lineage.demo.shore"}}]},
            {"id":"lineage", "min":0, "max":1, "step":"species",
             "options":[{"id":"other", "grants":[{"kind":"rule", "description":"Generic rule"}]}]}
        ]}),
    );
    let input = BuilderInput {
        species: Some(species.reference.clone()),
        ..Default::default()
    };
    let lineage = entry("lineage.demo.shore", json!({}));
    let spell = entry("spell.demo.tide", json!({"level": 0}));
    let result =
        serde_json::to_value(evaluate(&[species, lineage.clone(), spell], &input)).unwrap();
    let hidden = choice(&result, "/branch");
    assert_eq!(hidden["lineage"], true);
    assert_eq!(hidden["options"], json!([]));
    assert!(
        !serde_json::to_string(&result)
            .unwrap()
            .contains("private-branch")
    );

    let grant = choice(&result, "/grant");
    assert_eq!(grant["lineage"], true);
    assert_eq!(grant["step"], "species");
    assert_eq!(grant["options"][0]["entry"], json!(lineage.reference));
    let explicit = choice(&result, "/explicit");
    assert!(explicit.get("lineage").is_none());
    assert_eq!(explicit["step"], "options");
    assert!(choice(&result, "/lineage").get("lineage").is_none());
}

#[test]
fn kit_branches_preview_authorized_grants_and_nested_components_before_selection() {
    let data = json!({"choices":[{
        "id":"initial-supplies", "min":1, "max":1, "step":"options", "equipment":true,
        "options":[
            {"id":"a", "grants":[
                {"kind":"entry", "entry":{"target":"item.demo.lantern"}, "quantity":3},
                {"kind":"entry", "entry":{"target":"currency.demo.copper"}, "quantity":7}
            ], "choices":[{
                "id":"tool", "label":"Scegli uno strumento", "min":1, "max":1,
                "options":[{"id":"public", "entry":{"target":"item.demo.brush"}},
                           {"id":"other", "entry":{"target":"item.demo.private-brush"}}]
            }]},
            {"id":"b", "grants":[{"kind":"rule", "description":"Supplies from the table"}]},
            {"id":"c", "grants":[{"kind":"entry", "entry":{"target":"currency.demo.copper"}, "quantity":25}]},
            {"id":"restricted", "label":"Unavailable branch", "grants":[
                {"kind":"entry", "entry":{"target":"item.demo.private-lantern"}}
            ]}
        ]
    }]});
    assert!(validate_data("background", &data, "").is_empty());
    let background = entry("background.demo.reader", data);
    let lantern = entry("item.demo.lantern", json!({}));
    let copper = entry("currency.demo.copper", json!({"symbol":"cp"}));
    let mut input = BuilderInput {
        background: Some(background.reference.clone()),
        ..Default::default()
    };
    let catalog = [
        background,
        lantern.clone(),
        copper.clone(),
        entry("item.demo.brush", json!({})),
    ];
    let result = serde_json::to_value(evaluate(&catalog, &input)).unwrap();
    let kit = choice(&result, "/initial-supplies");
    assert_eq!(kit["equipment"], true);
    assert_eq!(kit["step"], "equipment");
    assert_eq!(kit["options"].as_array().unwrap().len(), 3);
    assert_eq!(
        kit["options"][0]["benefits"],
        json!([
            {"kind":"entry", "entry":lantern.reference, "quantity":3, "name":"lantern"},
            {"kind":"entry", "entry":copper.reference, "quantity":7, "name":"copper", "coin":"cp"}
        ])
    );
    assert_eq!(
        kit["options"][0]["pendingChoices"],
        json!([
            {"label":"Scegli uno strumento", "min":1, "max":1}
        ])
    );
    assert_eq!(kit["options"][2]["benefits"][0]["quantity"], 25);

    let kit_id = kit["id"].as_str().unwrap();
    input.choices.insert(kit_id.into(), vec!["a".into()]);
    let result = serde_json::to_value(evaluate(&catalog, &input)).unwrap();
    let component = choice(&result, "/tool");
    assert_eq!(component["equipment"], true);
    assert_eq!(component["step"], "equipment");
    assert_eq!(component["parentChoiceId"], kit_id);
    assert_eq!(component["parentOptionId"], "a");
    assert_eq!(component["options"].as_array().unwrap().len(), 1);
    assert_eq!(component["options"][0]["id"], "public");
    assert!(
        result["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["path"] == component["id"] && issue["code"] == "required_choices")
    );

    input.choices.insert(
        component["id"].as_str().unwrap().into(),
        vec!["other".into()],
    );
    let result = serde_json::to_value(evaluate(&catalog, &input)).unwrap();
    assert!(
        result["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["path"] == component["id"] && issue["code"] == "invalid_choice")
    );
}

#[test]
fn legacy_rule_kits_and_weapon_proficiencies_use_their_own_stages() {
    let class = entry(
        "class.demo.drifter",
        json!({"hitDie":"d8", "levels":[{
            "level":1, "choices":[
                {"id":"starting-equipment-1", "min":1, "max":1, "options":[
                    {"id":"supplies", "grants":[{"kind":"rule", "description":"A keepsake"}]}
                ]},
                {"id":"training", "min":1, "max":1, "options":[
                    {"id":"sabre", "entry":{"target":"weapon.demo.sabre"},
                     "grants":[{"kind":"proficiency", "entry":{"target":"weapon.demo.sabre"}}]}
                ]},
            {"id":"training-set", "min":1, "max":1, "options":[
                {"id":"set-one", "choices":[{"id":"weapons", "min":1, "max":1, "options":[
                    {"id":"sabre", "grants":[{"kind":"proficiency", "entry":{"target":"weapon.demo.sabre"}}]}
                ]}]}
            ]},
                {"id":"weapon-option", "step":"options", "min":0, "max":1, "options":[
                    {"id":"sabre", "entry":{"target":"weapon.demo.sabre"}}
                ]},
                {"id":"favorite", "step":"options", "min":0, "max":1, "options":[
                    {"id":"spark", "entry":{"target":"spell.demo.spark"}}
                ]}
            ]
        }]}),
    );
    let input = BuilderInput {
        classes: vec![class.reference.clone()],
        ..Default::default()
    };
    let catalog = [
        class,
        entry("weapon.demo.sabre", json!({})),
        entry("spell.demo.spark", json!({"level":0})),
    ];
    let result = serde_json::to_value(evaluate(&catalog, &input)).unwrap();
    let kit = choice(&result, "/starting-equipment-1");
    assert_eq!(kit["equipment"], true);
    assert_eq!(kit["step"], "equipment");
    let training = choice(&result, "/training");
    assert_eq!(training["equipment"], false);
    assert_eq!(training["step"], "proficiencies");
    assert_eq!(
        training["options"][0]["benefits"].as_array().unwrap().len(),
        1
    );
    assert_eq!(training["options"][0]["benefits"][0]["kind"], "proficiency");
    assert_eq!(choice(&result, "/training-set")["step"], "proficiencies");
    assert_eq!(choice(&result, "/favorite")["step"], "options");
    assert_eq!(choice(&result, "/weapon-option")["step"], "options");
}
