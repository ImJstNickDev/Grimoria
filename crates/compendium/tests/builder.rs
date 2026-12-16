use std::collections::BTreeMap;

use grimoria_compendium::{
    builder::{
        AbilityAssignment, AbilityMethod, Benefit, BuilderInput, CatalogEntry, EntryRef, evaluate,
    },
    parse_pack, validate_relations,
};
use serde_json::{Value, json};

fn authorized_pack() -> Vec<CatalogEntry> {
    let source = "glass2024";
    let rows = [
        (
            "class",
            "voyager",
            json!({
                "hitDie":"d8",
                "levels":[
                    {"level":1,"choices":[
                        {"id":"training","min":2,"max":2,"options":[
                            {"id":"balance","entry":{"target":"skill.glass2024.balance"},"grants":[{"kind":"proficiency","entry":{"target":"skill.glass2024.balance"}}]},
                            {"id":"navigation","entry":{"target":"skill.glass2024.navigation"},"grants":[{"kind":"proficiency","entry":{"target":"skill.glass2024.navigation"}}]},
                            {"id":"orientation","entry":{"target":"skill.glass2024.orientation"},"grants":[{"kind":"proficiency","entry":{"target":"skill.glass2024.orientation"}}]}
                        ]}
                    ]},
                    {"level":3,"features":[{"target":"feature.glass2024.patrol"}]},
                    {"level":7,"features":[{"target":"feature.glass2024.guide"}]}
                ]
            }),
        ),
        (
            "species",
            "hillfolk",
            json!({"movement":[{"mode":"walk","feet":30}]}),
        ),
        (
            "background",
            "cartographer",
            json!({"choices":[
                {"id":"route","min":1,"max":1,"options":[
                    {"id":"north","choices":[{"id":"weather","min":1,"max":1,"options":[
                        {"id":"clear","grants":[{"kind":"entry","entry":{"target":"trait.glass2024.clear-sky"}}]}
                    ]}]},
                    {"id":"south","grants":[{"kind":"entry","entry":{"target":"trait.glass2024.south-road"}}]}
                ]}
            ]}),
        ),
        ("trait", "clear-sky", json!({})),
        ("trait", "south-road", json!({})),
        ("skill", "orientation", json!({"ability":"wis"})),
        ("skill", "navigation", json!({"ability":"int"})),
        ("skill", "balance", json!({"ability":"dex"})),
        ("skill", "lore", json!({"ability":"int"})),
        (
            "feature",
            "patrol",
            json!({
                "choices":[{"id":"patrol","min":1,"max":1,"options":[
                    {"id":"deep","entry":{"target":"feat.glass2024.deep-patrol"}},
                    {"id":"short","entry":{"target":"feat.glass2024.short-patrol"}}
                ]}]
            }),
        ),
        (
            "feat",
            "deep-patrol",
            json!({"prerequisites":[{"kind":"all","conditions":[
                {"kind":"level","minimum":3,"class":{"target":"class.glass2024.voyager"}},
                {"kind":"ability","ability":"wis","minimum":13},
                {"kind":"entry","entry":{"target":"trait.glass2024.clear-sky"}}
            ]}]}),
        ),
        ("feat", "short-patrol", json!({})),
        (
            "feature",
            "guide",
            json!({
                "grants":[{"kind":"proficiency","entry":{"target":"skill.glass2024.lore"}}]
            }),
        ),
    ];
    let entries: Vec<Value> = rows.into_iter().map(|(kind, name, data)| json!({
        "id":format!("{kind}.{source}.{name}"),"kind":kind,"source":source,"revision":1,
        "visibility":"public", "translations":{"en":{"name":name,"description":"Synthetic."}},
        "data":data, "relations":[]
    })).collect();
    let pack = parse_pack(&json!({
        "manifest":{"schemaVersion":1,"id":"demo.atlas","name":"Demo Atlas","version":"1.0.0",
            "sources":[{"id":source,"name":"Atlas","edition":"2024","family":"atlas"}],
            "languages":["en"],"dependencies":[]},
        "entries":entries
    }))
    .unwrap();
    assert!(validate_relations(&pack, &BTreeMap::new()).is_empty());
    pack.entries
        .into_iter()
        .map(|entry| CatalogEntry {
            reference: EntryRef {
                pack_id: pack.manifest.id.clone(),
                pack_version: pack.manifest.version.clone(),
                entry_id: entry.id,
                revision: entry.revision,
            },
            kind: entry.kind,
            name: entry.translations["en"].name.clone(),
            edition: pack
                .manifest
                .sources
                .iter()
                .find(|source| source.id == entry.source)
                .unwrap()
                .edition
                .clone(),
            data: entry.data,
            relations: entry.relations,
            dependencies: BTreeMap::new(),
            homebrew: false,
            selectable: true,
            operational: Default::default(),
        })
        .collect()
}

fn entry(rows: &[CatalogEntry], name: &str) -> EntryRef {
    rows.iter()
        .find(|row| row.name == name)
        .unwrap()
        .reference
        .clone()
}

fn selection(choices: &mut BTreeMap<String, Vec<String>>, id: &str, values: &[&str]) {
    choices.insert(
        id.to_owned(),
        values.iter().map(|value| (*value).to_owned()).collect(),
    );
}

#[test]
fn guided_replay_to_seven_revalidates_nested_and_later_choices_without_regranting() {
    let catalog = authorized_pack();
    let mut input = BuilderInput {
        species: Some(entry(&catalog, "hillfolk")),
        background: Some(entry(&catalog, "cartographer")),
        classes: vec![entry(&catalog, "voyager"); 7],
        abilities: Some(AbilityAssignment {
            method: AbilityMethod::PhysicalRolls,
            scores: [
                ("str", 10),
                ("dex", 15),
                ("con", 14),
                ("int", 12),
                ("wis", 13),
                ("cha", 8),
            ]
            .into_iter()
            .map(|(name, score)| (name.to_owned(), score))
            .collect(),
        }),
        ..Default::default()
    };
    let initial = evaluate(&catalog, &input);
    assert_eq!(initial.levels.len(), 7);
    let route = initial
        .choices
        .iter()
        .find(|group| group.label == "route")
        .unwrap();
    let training = initial
        .choices
        .iter()
        .find(|group| group.label == "training")
        .unwrap();
    let patrol = initial
        .choices
        .iter()
        .find(|group| group.label == "patrol")
        .unwrap();
    assert!(
        !patrol
            .options
            .iter()
            .find(|option| option.id == "deep")
            .unwrap()
            .available
    );
    selection(&mut input.choices, &route.id, &["north"]);
    selection(
        &mut input.choices,
        &training.id,
        &["navigation", "navigation"],
    );
    let nested = evaluate(&catalog, &input);
    assert!(
        nested
            .issues
            .iter()
            .any(|issue| issue.code == "duplicate_choice")
    );
    let weather = nested
        .choices
        .iter()
        .find(|group| group.label == "weather")
        .unwrap();
    selection(&mut input.choices, &weather.id, &["clear"]);
    selection(&mut input.choices, &training.id, &["navigation", "balance"]);
    selection(&mut input.choices, &patrol.id, &["deep"]);
    let complete = evaluate(&catalog, &input);
    assert!(complete.complete, "{:?}", complete.issues);
    assert_eq!(complete.class_levels[0].level, 7);
    assert_eq!(
        complete
            .grants
            .iter()
            .filter(|grant| matches!(&grant.benefit,
        Benefit::Proficiency{entry} if entry.entry_id.ends_with(".navigation")))
            .count(),
        1
    );
    selection(&mut input.choices, &route.id, &["south"]);
    let changed = evaluate(&catalog, &input);
    assert!(!changed.complete);
    assert!(!changed.retained_choices.contains_key(&patrol.id));
    assert!(!changed.retained_choices.contains_key(&weather.id));
    assert_eq!(
        changed.retained_choices[&training.id],
        ["navigation", "balance"]
    );
}

#[test]
fn invalid_rule_is_diagnostic_and_does_not_apply_grants() {
    let mut catalog = authorized_pack();
    let voyage = catalog
        .iter_mut()
        .find(|row| row.name == "voyager")
        .unwrap();
    voyage.data["levels"][0]["choices"][0]["options"][0]["prerequisites"] =
        json!([{"kind":"ability","ability":"wis","minimum":"thirteen"}]);
    let input = BuilderInput {
        classes: vec![entry(&catalog, "voyager")],
        ..Default::default()
    };
    let result = evaluate(&catalog, &input);
    let training = result
        .choices
        .iter()
        .find(|group| group.label == "training")
        .unwrap();
    assert_eq!(training.options[0].issues[0].code, "invalid_rule");
    assert!(!training.options[0].available);
}

#[test]
fn successive_replacements_preserve_history_and_apply_only_the_last_option() {
    let mut catalog = authorized_pack();
    let mut final_feat = catalog
        .iter()
        .find(|row| row.name == "short-patrol")
        .unwrap()
        .clone();
    final_feat.reference.entry_id = "feat.glass2024.final-patrol".to_owned();
    final_feat.name = "final-patrol".to_owned();
    catalog.push(final_feat);
    let voyager = catalog
        .iter_mut()
        .find(|row| row.name == "voyager")
        .unwrap();
    let rows = voyager.data["levels"].as_array_mut().unwrap();
    rows.insert(
        2,
        json!({"level":4,"replacements":[{"id":"patrol","kind":"feat","options":[
            {"id":"deep","entry":{"target":"feat.glass2024.deep-patrol"}}
        ]}]}),
    );
    rows.insert(
        3,
        json!({"level":5,"replacements":[{"id":"patrol","kind":"feat","options":[
            {"id":"final","entry":{"target":"feat.glass2024.final-patrol"}}
        ]}]}),
    );
    assert!(
        grimoria_compendium::domain_schema::validate_data("class", &voyager.data, "").is_empty()
    );
    let mut input = BuilderInput {
        species: Some(entry(&catalog, "hillfolk")),
        background: Some(entry(&catalog, "cartographer")),
        classes: vec![entry(&catalog, "voyager"); 5],
        abilities: Some(AbilityAssignment {
            method: AbilityMethod::PhysicalRolls,
            scores: [
                ("str", 10),
                ("dex", 15),
                ("con", 14),
                ("int", 12),
                ("wis", 13),
                ("cha", 8),
            ]
            .into_iter()
            .map(|(name, score)| (name.to_owned(), score))
            .collect(),
        }),
        ..Default::default()
    };
    let initial = evaluate(&catalog, &input);
    for (group, options) in [
        ("route", &["north"][..]),
        ("training", &["navigation", "balance"][..]),
        ("patrol", &["short"][..]),
    ] {
        let choice = initial
            .choices
            .iter()
            .find(|row| row.label == group)
            .unwrap();
        selection(&mut input.choices, &choice.id, options);
    }
    let nested = evaluate(&catalog, &input);
    let weather = nested
        .choices
        .iter()
        .find(|row| row.label == "weather")
        .unwrap();
    selection(&mut input.choices, &weather.id, &["clear"]);
    let selected = evaluate(&catalog, &input);
    let first = selected
        .replacements
        .iter()
        .find(|row| row.level == 4)
        .unwrap();
    input.replacements.insert(
        first.id.clone(),
        grimoria_compendium::builder::ReplacementInput {
            choice_id: first.candidates[0].id.clone(),
            old_option: "short".to_owned(),
            new_option: "deep".to_owned(),
        },
    );
    let replaced = evaluate(&catalog, &input);
    let later = replaced
        .replacements
        .iter()
        .find(|row| row.level == 5)
        .unwrap();
    assert_eq!(later.candidates.len(), 1);
    assert_eq!(later.candidates[0].id, first.id);
    input.replacements.insert(
        later.id.clone(),
        grimoria_compendium::builder::ReplacementInput {
            choice_id: first.id.clone(),
            old_option: "deep".to_owned(),
            new_option: "final".to_owned(),
        },
    );
    let complete = evaluate(&catalog, &input);
    assert!(complete.complete, "{:?}", complete.issues);
    assert_eq!(complete.applied_replacements.len(), 2);
    let active_feats: Vec<_> = complete
        .grants
        .iter()
        .filter_map(|row| match &row.benefit {
            Benefit::Entry { entry, .. } if entry.entry_id.starts_with("feat.") => {
                Some(entry.entry_id.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(active_feats, ["feat.glass2024.final-patrol"]);
}

#[test]
fn an_unavailable_exact_prerequisite_cannot_be_waived() {
    let mut catalog = authorized_pack();
    catalog.retain(|row| row.name != "clear-sky");
    let deep = catalog
        .iter_mut()
        .find(|row| row.name == "deep-patrol")
        .unwrap();
    deep.data["prerequisites"] = json!([{"kind":"any","conditions":[
        {"kind":"level","minimum":19},
        {"kind":"entry","entry":{"target":"trait.glass2024.clear-sky"}}
    ]}]);
    let input = BuilderInput {
        classes: vec![entry(&catalog, "voyager"); 3],
        prerequisite_waivers: [entry(&catalog, "deep-patrol")].into_iter().collect(),
        ..Default::default()
    };
    let result = evaluate(&catalog, &input);
    let patrol = result
        .choices
        .iter()
        .find(|row| row.label == "patrol")
        .unwrap();
    let deep = patrol.options.iter().find(|row| row.id == "deep").unwrap();
    assert!(!deep.available);
    assert_eq!(deep.issues[0].code, "reference_unavailable");
    assert!(!deep.issues[0].message.contains("clear-sky"));
}

#[test]
fn shared_grant_has_one_benefit_with_both_sources() {
    let mut catalog = authorized_pack();
    let target = entry(&catalog, "south-road");
    for name in ["hillfolk", "cartographer"] {
        let row = catalog.iter_mut().find(|row| row.name == name).unwrap();
        row.relations.push(grimoria_compendium::Relation {
            kind: "grants".to_owned(),
            target: target.entry_id.clone(),
        });
    }
    let input = BuilderInput {
        species: Some(entry(&catalog, "hillfolk")),
        background: Some(entry(&catalog, "cartographer")),
        classes: vec![entry(&catalog, "voyager")],
        ..Default::default()
    };
    let result = evaluate(&catalog, &input);
    let grants: Vec<_> = result
        .grants
        .iter()
        .filter(|row| {
            matches!(&row.benefit,
        Benefit::Entry {entry,..} if entry==&target)
        })
        .collect();
    assert_eq!(grants.len(), 1);
    let proof = serde_json::to_value(grants[0]).unwrap();
    assert_eq!(
        proof["alsoGrantedBy"][0]["source"]["entryId"],
        "background.glass2024.cartographer"
    );
}

#[test]
fn currency_awarded_by_two_sources_keeps_both_quantities() {
    let mut catalog = authorized_pack();
    let mut currency = catalog
        .iter()
        .find(|row| row.name == "south-road")
        .unwrap()
        .clone();
    currency.kind = "currency".to_owned();
    currency.reference.entry_id = "currency.glass2024.copper".to_owned();
    currency.data = json!({"symbol":"cp"});
    assert!(
        grimoria_compendium::domain_schema::validate_data("currency", &currency.data, "")
            .is_empty()
    );
    let reference = currency.reference.clone();
    catalog.push(currency);
    for (name, quantity) in [("hillfolk", 3), ("cartographer", 7)] {
        let row = catalog.iter_mut().find(|row| row.name == name).unwrap();
        row.data["grants"] =
            json!([{"kind":"entry","entry":{"target":reference.entry_id},"quantity":quantity}]);
    }
    let input = BuilderInput {
        species: Some(entry(&catalog, "hillfolk")),
        background: Some(entry(&catalog, "cartographer")),
        classes: vec![entry(&catalog, "voyager")],
        ..Default::default()
    };
    let result = evaluate(&catalog, &input);
    let quantity: u64 = result
        .grants
        .iter()
        .filter_map(|row| match &row.benefit {
            Benefit::Entry { entry, quantity } if entry == &reference => Some(quantity),
            _ => None,
        })
        .sum();
    assert_eq!(quantity, 10);
}

#[test]
fn an_embedded_reference_uses_its_declared_dependency_release() {
    let mut catalog = authorized_pack();
    let index = catalog
        .iter()
        .position(|row| row.name == "south-road")
        .unwrap();
    let mut old = catalog.remove(index);
    old.reference.pack_id = "demo.routes".to_owned();
    old.reference.pack_version = "1.5.0".to_owned();
    let mut new = old.clone();
    new.reference.pack_version = "2.0.0".to_owned();
    new.reference.revision = 2;
    let species = catalog
        .iter_mut()
        .find(|row| row.name == "hillfolk")
        .unwrap();
    species
        .dependencies
        .insert("demo.routes".to_owned(), "1.5.0".to_owned());
    species.data["traits"] = json!([{"target":old.reference.entry_id}]);
    let input = BuilderInput {
        species: Some(species.reference.clone()),
        ..Default::default()
    };
    catalog.extend([old.clone(), new.clone()]);
    let result = evaluate(&catalog, &input);
    assert!(result.references.contains(&old.reference));
    assert!(!result.references.contains(&new.reference));

    catalog.retain(|entry| entry.reference != old.reference);
    let incompatible = evaluate(&catalog, &input);
    assert!(!incompatible.references.contains(&new.reference));
    assert!(
        incompatible
            .issues
            .iter()
            .any(|issue| issue.code == "grant_unavailable" && issue.count == Some(1))
    );
}

#[test]
fn authored_labels_are_retained_without_changing_choice_keys() {
    let mut catalog = authorized_pack();
    let background = catalog
        .iter_mut()
        .find(|row| row.name == "cartographer")
        .unwrap();
    background.data["choices"][0]["label"] = json!("Scegli una rotta");
    background.data["choices"][0]["options"][0]["label"] = json!("Verso nord");
    assert!(
        grimoria_compendium::domain_schema::validate_data("background", &background.data, "")
            .is_empty()
    );
    let input = BuilderInput {
        background: Some(background.reference.clone()),
        ..Default::default()
    };
    let result = evaluate(&catalog, &input);
    let route = result
        .choices
        .iter()
        .find(|row| row.label == "Scegli una rotta")
        .unwrap();
    assert!(route.id.ends_with("/route"));
    assert_eq!(route.options[0].id, "north");
    assert_eq!(route.options[0].name, "Verso nord");
}
