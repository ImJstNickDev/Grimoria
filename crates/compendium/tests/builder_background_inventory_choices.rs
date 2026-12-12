use std::collections::BTreeMap;

use grimoria_compendium::{
    builder::{Benefit, BuilderInput, BuilderResult, CatalogEntry, ChoiceView, EntryRef, evaluate},
    domain_schema::validate_data,
};
use serde_json::{Value, json};

fn entry(id: &str, data: Value) -> CatalogEntry {
    CatalogEntry {
        reference: EntryRef {
            entry_id: id.into(),
            pack_id: "demo.core".into(),
            pack_version: "1.0.0".into(),
            revision: 1,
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

fn choice<'a>(result: &'a BuilderResult, suffix: &str) -> &'a ChoiceView {
    result
        .choices
        .iter()
        .find(|row| row.id.ends_with(suffix))
        .unwrap()
}

fn select(input: &mut BuilderInput, id: &str, selected: &[&str]) {
    input.choices.insert(
        id.into(),
        selected.iter().map(|value| (*value).into()).collect(),
    );
}

fn kind_count(result: &BuilderResult, id: &str) -> u64 {
    result
        .grants
        .iter()
        .filter_map(|grant| match &grant.benefit {
            Benefit::Entry { entry, quantity } if entry.entry_id == id => Some(*quantity),
            _ => None,
        })
        .sum()
}

#[test]
fn background_specialty_keeps_optional_distinct_selections_up_to_the_printed_limit() {
    let data = json!({"choices":[{
        "id":"specialties","min":0,"max":3,"step":"options","options":[
            {"id":"a","entry":{"target":"option.demo.a"}},
            {"id":"b","entry":{"target":"option.demo.b"}},
            {"id":"c","entry":{"target":"option.demo.c"}},
            {"id":"d","entry":{"target":"option.demo.d"}}
        ]
    }]});
    assert!(validate_data("background", &data, "").is_empty());
    let background = entry("background.demo.troupe", data);
    let mut input = BuilderInput {
        background: Some(background.reference.clone()),
        ..Default::default()
    };
    let catalog = [
        background,
        entry("option.demo.a", json!({})),
        entry("option.demo.b", json!({})),
        entry("option.demo.c", json!({})),
        entry("option.demo.d", json!({})),
    ];
    let initial = evaluate(&catalog, &input);
    let group = choice(&initial, "/specialties");
    assert_eq!((group.min, group.max), (0, 3));
    let id = group.id.clone();
    assert!(!initial.issues.iter().any(|issue| issue.path == id));
    for selected in [&["d"][..], &["a", "b", "c"][..]] {
        select(&mut input, &id, selected);
        let accepted = evaluate(&catalog, &input);
        assert_eq!(accepted.retained_choices[&id], selected);
        assert!(!accepted.issues.iter().any(|issue| issue.path == id));
    }
    for (selected, code) in [
        (&["a", "b", "c", "d"][..], "too_many_choices"),
        (&["a", "a"][..], "duplicate_choice"),
    ] {
        select(&mut input, &id, selected);
        let rejected = evaluate(&catalog, &input);
        assert!(
            rejected
                .issues
                .iter()
                .any(|issue| issue.path == id && issue.code == code)
        );
    }
}

#[test]
fn a_background_switches_between_a_bundle_and_a_tool_independently_of_language_training() {
    let data = json!({"grants":[
        {"kind":"entry","entry":{"target":"equipment.demo.letter"}},
        {"kind":"entry","entry":{"target":"currency.demo.gold"},"quantity":15},
        {"kind":"proficiency","entry":{"target":"language.demo.coastal"}}
    ],"choices":[
        {"id":"outfit","min":1,"max":1,"equipment":true,"options":[
            {"id":"bundle","grants":[
                {"kind":"entry","entry":{"target":"equipment.demo.mule"},"quantity":1},
                {"kind":"entry","entry":{"target":"equipment.demo.cart"},"quantity":1}
            ]},
            {"id":"tools","choices":[{"id":"kit-tool","min":1,"max":1,"equipment":true,"options":[
                {"id":"pliers","entry":{"target":"equipment.demo.pliers"}},
                {"id":"plane","entry":{"target":"equipment.demo.plane"}}
            ]}]}
        ]},
        {"id":"training","min":1,"max":1,"step":"proficiencies","options":[
            {"id":"navigator","grants":[{"kind":"proficiency","entry":{"target":"equipment.demo.navigator"}}]},
            {"id":"language","choices":[{"id":"additional-language","min":1,"max":1,"step":"proficiencies","options":[
                {"id":"coastal","grants":[{"kind":"proficiency","entry":{"target":"language.demo.coastal"}}]},
                {"id":"upland","grants":[{"kind":"proficiency","entry":{"target":"language.demo.upland"}}]}
            ]}]}
        ]}
    ]});
    assert!(validate_data("background", &data, "").is_empty());
    let mut background = entry("background.demo.trader", data);
    let mut letter = entry("equipment.demo.letter", json!({}));
    letter.operational.provider = true;
    letter.selectable = false;
    background.operational.qualified_grants.insert(
        "/grants/0/entry/target".into(),
        BTreeMap::from([(letter.reference.entry_id.clone(), letter.reference.clone())]),
    );
    let mut input = BuilderInput {
        background: Some(background.reference.clone()),
        ..Default::default()
    };
    let catalog = [
        background,
        letter,
        entry("equipment.demo.mule", json!({})),
        entry("equipment.demo.cart", json!({})),
        entry("equipment.demo.navigator", json!({"category":"tool"})),
        entry("equipment.demo.pliers", json!({"category":"tool"})),
        entry("equipment.demo.plane", json!({"category":"tool"})),
        entry("currency.demo.gold", json!({"symbol":"GP"})),
        entry("language.demo.coastal", json!({})),
        entry("language.demo.upland", json!({})),
    ];
    let initial = evaluate(&catalog, &input);
    let outfit = choice(&initial, "/outfit").id.clone();
    let training = choice(&initial, "/training").id.clone();
    select(&mut input, &outfit, &["bundle"]);
    select(&mut input, &training, &["language"]);
    let train = evaluate(&catalog, &input);
    let language = choice(&train, "/additional-language");
    assert!(
        !language
            .options
            .iter()
            .find(|row| row.id == "coastal")
            .unwrap()
            .available
    );
    let language_id = language.id.clone();
    select(&mut input, &language_id, &["upland"]);
    let bundled = evaluate(&catalog, &input);
    assert_eq!(kind_count(&bundled, "equipment.demo.mule"), 1);
    assert_eq!(kind_count(&bundled, "equipment.demo.cart"), 1);
    assert_eq!(kind_count(&bundled, "equipment.demo.letter"), 1);
    assert_eq!(kind_count(&bundled, "currency.demo.gold"), 15);
    assert_eq!(kind_count(&bundled, "equipment.demo.pliers"), 0);
    assert!(bundled.grants.iter().any(
        |grant| matches!(&grant.benefit, Benefit::Proficiency {entry}
        if entry.entry_id == "language.demo.upland")
    ));

    select(&mut input, &training, &["navigator"]);
    select(&mut input, &outfit, &["tools"]);
    let partial = evaluate(&catalog, &input);
    let tool = choice(&partial, "/kit-tool").id.clone();
    select(&mut input, &tool, &["pliers"]);
    let equipped = evaluate(&catalog, &input);
    assert_eq!(kind_count(&equipped, "equipment.demo.mule"), 0);
    assert_eq!(kind_count(&equipped, "equipment.demo.cart"), 0);
    assert_eq!(kind_count(&equipped, "equipment.demo.pliers"), 1);
    assert_eq!(kind_count(&equipped, "currency.demo.gold"), 15);
    assert!(!equipped.retained_choices.contains_key(&language_id));
    assert!(equipped.grants.iter().any(
        |grant| matches!(&grant.benefit, Benefit::Proficiency {entry}
        if entry.entry_id == "equipment.demo.navigator")
    ));
    assert!(!equipped.grants.iter().any(
        |grant| matches!(&grant.benefit, Benefit::Proficiency {entry}
        if entry.entry_id == "language.demo.upland" || entry.entry_id == "equipment.demo.pliers")
    ));
}
