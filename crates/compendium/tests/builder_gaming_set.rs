use std::collections::BTreeMap;

use grimoria_compendium::{
    builder::{Benefit, BuilderInput, CatalogEntry, EntryRef, evaluate, evaluate_advancement},
    domain_schema::validate_data,
};
use serde_json::{Value, json};

fn entry(id: &str, data: Value, selectable: bool) -> CatalogEntry {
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
        selectable,
        operational: Default::default(),
    }
}

fn fixture(fixed: bool) -> Vec<CatalogEntry> {
    let linked = json!({
        "kind":"gamingSet", "fromChoice":"gaming-set-proficiency", "quantity":2,
        "options":[
            {"entry":{"target":"equipment.demo.tiles"},"proficiency":{"target":"equipment.demo.tiles"}},
            {"entry":{"target":"equipment.demo.cubes"},"proficiency":{"target":"equipment.demo.cubes"}},
            {"entry":{"target":"equipment.demo.forbidden"},"proficiency":{"target":"equipment.demo.forbidden"}}
        ],
        "note":"Il set da gioco segue la competenza del background."
    });
    let mut origin = json!({"choices":[
        {"id":"gaming-set-proficiency","step":"proficiencies","min":1,"max":1,"options":[
            {"id":"cubes","entry":{"target":"equipment.demo.cubes"},
             "grants":[{"kind":"proficiency","entry":{"target":"equipment.demo.cubes"}}]},
            {"id":"tiles","entry":{"target":"equipment.demo.tiles"},
             "grants":[{"kind":"proficiency","entry":{"target":"equipment.demo.tiles"}}]},
            {"id":"forbidden","entry":{"target":"equipment.demo.forbidden"},
             "grants":[{"kind":"proficiency","entry":{"target":"equipment.demo.forbidden"}}]}
        ]}
    ]});
    if fixed {
        origin["grants"] = json!([linked]);
    } else {
        origin["choices"].as_array_mut().unwrap().push(json!({
            "id":"starting-equipment","min":1,"max":1,"step":"options","equipment":true,"options":[
                {"id":"kit","grants":[linked]},
                {"id":"coins","grants":[{"kind":"entry","entry":{"target":"currency.demo.copper"},"quantity":5}]}
            ]
        }));
    }
    let errors = validate_data("background", &origin, "");
    assert!(errors.is_empty(), "{errors:?}");
    vec![
        entry("background.demo.guard", origin, true),
        entry(
            "equipment.demo.tiles",
            json!({"category":"gaming-set"}),
            true,
        ),
        entry(
            "equipment.demo.cubes",
            json!({"category":"gaming-set"}),
            true,
        ),
        entry(
            "equipment.demo.forbidden",
            json!({"category":"gaming-set"}),
            false,
        ),
        entry("currency.demo.copper", json!({"symbol":"cp"}), true),
    ]
}

#[test]
fn linked_tools_use_only_the_starting_proficiency_of_the_same_source() {
    let mut catalog = fixture(false);
    for equipment in &mut catalog[1..4] {
        equipment.data = json!({"tags": ["at"]});
    }
    catalog[0].data["choices"][1]["options"][0]["grants"][0]["kind"] =
        json!("equipmentFromProficiency");
    let origin = catalog[0].reference.clone();
    let kit = catalog[0].data["choices"].clone();
    let class = entry(
        "class.demo.keeper",
        json!({"hitDie": "d8", "levels": [{"level": 1, "choices": kit}]}),
        true,
    );
    let traveler = entry(
        "class.demo.traveler",
        json!({"hitDie": "d8", "levels": [{"level": 1, "grants": [
            {"kind": "entry", "entry": {"target": "equipment.demo.tiles"}}
        ]}]}),
        true,
    );
    let valid = validate_data("background", &catalog[0].data, "/data");
    assert!(valid.is_empty(), "{valid:?}");
    let duplicate = &mut catalog[0].data["choices"][1]["options"][0]["grants"][0];
    duplicate["options"][1]["proficiency"] = duplicate["options"][0]["proficiency"].clone();
    assert!(
        validate_data("background", &catalog[0].data, "/data")
            .iter()
            .any(|issue| issue.path.ends_with("/options/1/proficiency"))
    );
    catalog[0].data["choices"][1]["options"][0]["grants"][0]["options"][1]["proficiency"] =
        json!({"target": "equipment.demo.cubes"});
    let class_ref = class.reference.clone();
    let traveler_ref = traveler.reference.clone();
    catalog.extend([class, traveler]);
    let tiles = catalog[1].reference.clone();
    let cubes = catalog[2].reference.clone();
    let owns = |result: &grimoria_compendium::builder::BuilderResult,
                source: &EntryRef,
                item: &EntryRef,
                quantity| {
        result
            .grants
            .iter()
            .filter(|grant| {
                &grant.source == source
                    && matches!(&grant.benefit, Benefit::Entry {entry, quantity: amount}
                if entry == item && *amount == quantity)
            })
            .count()
    };

    let mut input = BuilderInput {
        background: Some(origin.clone()),
        classes: vec![traveler_ref.clone()],
        ..BuilderInput::default()
    };
    let background_kit = format!("{}/background/starting-equipment", origin.key());
    let background_proficiency = format!("{}/background/gaming-set-proficiency", origin.key());
    input
        .choices
        .insert(background_kit.clone(), vec!["kit".into()]);
    let preexisting_item = evaluate(&catalog, &input);
    assert_eq!(owns(&preexisting_item, &traveler_ref, &tiles, 1), 1);
    assert_eq!(owns(&preexisting_item, &origin, &tiles, 2), 0);

    input.classes = vec![class_ref.clone()];
    let initial = evaluate(&catalog, &input);
    let class_group = |suffix: &str| {
        initial
            .choices
            .iter()
            .find(|row| row.source == class_ref && row.id.ends_with(suffix))
            .unwrap()
            .id
            .clone()
    };
    let class_kit = class_group("/starting-equipment");
    let class_proficiency = class_group("/gaming-set-proficiency");
    input.choices.insert(class_kit.clone(), vec!["kit".into()]);
    input
        .choices
        .insert(class_proficiency, vec!["tiles".into()]);
    let class_only = evaluate(&catalog, &input);
    assert_eq!(owns(&class_only, &class_ref, &tiles, 2), 1);
    assert_eq!(owns(&class_only, &origin, &tiles, 2), 0);

    input
        .choices
        .insert(background_proficiency, vec!["cubes".into()]);
    let with_both = evaluate(&catalog, &input);
    assert_eq!(owns(&with_both, &class_ref, &tiles, 2), 1);
    assert_eq!(owns(&with_both, &origin, &cubes, 2), 1);
    input.choices.insert(class_kit, vec!["coins".into()]);
    let different_kit = evaluate(&catalog, &input);
    assert_eq!(owns(&different_kit, &class_ref, &tiles, 2), 0);
    assert_eq!(owns(&different_kit, &origin, &cubes, 2), 1);

    input.classes = vec![traveler_ref, class_ref.clone()];
    let advancement = evaluate_advancement(&catalog, &input, 1);
    assert!(
        advancement
            .choices
            .iter()
            .all(|choice| choice.source != class_ref)
    );
    assert_eq!(owns(&advancement, &class_ref, &tiles, 2), 0);
}

#[test]
fn linked_starting_set_is_granted_only_by_its_kit_and_updates_with_proficiency() {
    let catalog = fixture(false);
    let origin = &catalog[0];
    let group = |id| format!("{}/background/{id}", origin.reference.key());
    let mut input = BuilderInput {
        background: Some(origin.reference.clone()),
        ..Default::default()
    };
    input
        .choices
        .insert(group("starting-equipment"), vec!["kit".into()]);
    input
        .choices
        .insert(group("gaming-set-proficiency"), vec!["tiles".into()]);
    let tiles = &catalog[1].reference;
    let cubes = &catalog[2].reference;
    let with_tiles = evaluate(&catalog, &input);
    let grants = &with_tiles.grants;
    assert!(grants.iter().any(|grant| grant.source == origin.reference
        && grant.benefit
            == (Benefit::Entry {
                entry: tiles.clone(),
                quantity: 2
            })));
    assert!(grants.iter().any(|grant| grant.benefit
        == (Benefit::Proficiency {
            entry: tiles.clone()
        })));
    assert_eq!(
        with_tiles.shop.as_ref().unwrap().sources[0].items[0].entry,
        *tiles
    );
    assert_eq!(
        with_tiles.shop.as_ref().unwrap().sources[0].items[0].quantity,
        2
    );

    input
        .choices
        .insert(group("gaming-set-proficiency"), vec!["cubes".into()]);
    let with_cubes = evaluate(&catalog, &input);
    assert_eq!(
        with_cubes.shop.as_ref().unwrap().sources[0].items[0].entry,
        *cubes
    );
    assert!(!with_cubes.references.contains(tiles));

    input
        .choices
        .insert(group("starting-equipment"), vec!["coins".into()]);
    let with_coins = evaluate(&catalog, &input);
    assert!(with_coins.grants.iter().any(|grant| grant.benefit
        == (Benefit::Proficiency {
            entry: cubes.clone()
        })));
    assert!(
        !with_coins
            .grants
            .iter()
            .any(|grant| matches!(&grant.benefit, Benefit::Entry {entry, ..} if entry == cubes))
    );
    assert_eq!(with_coins.shop.as_ref().unwrap().budget_copper, 5);
}

#[test]
fn fixed_linked_gear_cannot_use_an_item_instead_of_the_declared_proficiency() {
    let mut catalog = fixture(true);
    catalog[2].data = json!({"category":"gaming-set","cost":{"amount":0,"currency":{"target":"currency.demo.copper"}}});
    let origin = &catalog[0];
    let proficiency = format!(
        "{}/background/gaming-set-proficiency",
        origin.reference.key()
    );
    let mut input = BuilderInput {
        background: Some(origin.reference.clone()),
        ..Default::default()
    };
    input
        .purchases
        .push(grimoria_compendium::builder::PurchaseInput {
            entry: catalog[2].reference.clone(),
            quantity: 1,
        });
    input
        .choices
        .insert(proficiency.clone(), vec!["forbidden".into()]);
    let result = evaluate(&catalog, &input);
    assert!(
        result
            .shop
            .as_ref()
            .unwrap()
            .sources
            .iter()
            .flat_map(|source| &source.items)
            .next()
            .is_none()
    );
    assert!(
        !serde_json::to_string(&result.choices)
            .unwrap()
            .contains("forbidden")
    );
    assert!(result.grants.iter().any(|grant| matches!(&grant.benefit, Benefit::Rule {description} if description.contains("set da gioco"))));

    input.choices.insert(proficiency, vec!["tiles".into()]);
    let result = evaluate(&catalog, &input);
    assert_eq!(
        result.shop.as_ref().unwrap().sources[0].items[0].entry,
        catalog[1].reference
    );
}

#[test]
fn free_starting_set_is_an_equipment_choice_with_a_manual_fallback() {
    let source = entry(
        "background.demo.traveller",
        json!({"choices":[{
            "id":"gaming-set", "label":"Scegli un set da gioco", "step":"equipment", "equipment":true,
            "min":1, "max":1, "options":[
                {"id":"tiles", "grants":[{"kind":"entry","entry":{"target":"equipment.demo.tiles"},"quantity":1}]},
                {"id":"private", "grants":[{"kind":"entry","entry":{"target":"equipment.demo.private"},"quantity":1}]}
            ]
        }]}),
        true,
    );
    let mut catalog = vec![
        source.clone(),
        entry(
            "equipment.demo.tiles",
            json!({"category":"gaming-set"}),
            true,
        ),
        entry(
            "equipment.demo.private",
            json!({"category":"gaming-set"}),
            false,
        ),
    ];
    let mut input = BuilderInput {
        background: Some(source.reference.clone()),
        ..Default::default()
    };
    let result = evaluate(&catalog, &input);
    assert_eq!(
        result.choices[0].step,
        grimoria_compendium::builder::ChoiceStep::Equipment
    );
    assert_eq!(result.choices[0].options.len(), 1);
    assert_eq!(result.choices[0].options[0].name, "tiles");

    input
        .choices
        .insert(result.choices[0].id.clone(), vec!["tiles".into()]);
    let result = evaluate(&catalog, &input);
    assert!(result.grants.iter().any(|grant| matches!(&grant.benefit, Benefit::Entry {entry, quantity: 1} if *entry == catalog[1].reference)));
    assert!(
        !result
            .grants
            .iter()
            .any(|grant| matches!(&grant.benefit, Benefit::Proficiency { .. }))
    );

    catalog[1].selectable = false;
    input.choices.clear();
    let result = serde_json::to_value(evaluate(&catalog, &input)).unwrap();
    assert_eq!(result["choices"][0]["options"], json!([]));
    assert!(
        result["choices"][0]["equipmentNote"]
            .as_str()
            .unwrap()
            .contains("Dungeon Master")
    );
    assert_eq!(result["choices"][0]["min"], 0);
}

#[test]
fn same_source_direct_training_resolves_its_linked_set() {
    let mut catalog = fixture(true);
    catalog[0].data["grants"][0]["options"][0]["proficiency"]["target"] =
        json!("proficiency.demo.tiles");
    catalog[0].data["choices"][0]["options"][1] = json!({
        "id":"tiles", "entry":{"target":"proficiency.demo.tiles"}
    });
    let training = entry("proficiency.demo.tiles", json!({"category":"tool"}), true);
    let skill = training.reference.clone();
    catalog.push(training);
    let source = &catalog[0];
    let choice = format!(
        "{}/background/gaming-set-proficiency",
        source.reference.key()
    );
    let mut input = BuilderInput {
        background: Some(source.reference.clone()),
        ..Default::default()
    };
    input.choices.insert(choice.clone(), vec!["tiles".into()]);
    let result = evaluate(&catalog, &input);
    assert!(
        result
            .grants
            .iter()
            .any(|grant| matches!(&grant.benefit, Benefit::Proficiency {entry} if *entry == skill))
    );
    assert_eq!(
        result.shop.as_ref().unwrap().sources[0].items[0].entry,
        catalog[1].reference
    );

    catalog[0].data["choices"][0]["options"][0] = json!({
        "id":"cubes", "entry":{"target":"equipment.demo.cubes"}
    });
    input.choices.insert(choice, vec!["cubes".into()]);
    let result = evaluate(&catalog, &input);
    assert_eq!(
        result.shop.as_ref().unwrap().sources[0].items[0].quantity,
        1
    );
    assert!(
        !result
            .grants
            .iter()
            .any(|grant| matches!(&grant.benefit, Benefit::Proficiency { .. }))
    );
}
