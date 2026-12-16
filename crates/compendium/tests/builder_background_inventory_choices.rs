use std::collections::BTreeMap;

use grimoria_compendium::{
    builder::{
        Benefit, BuilderInput, BuilderResult, CatalogEntry, ChoiceView, EntryRef, evaluate,
        evaluate_advancement,
    },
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

#[test]
fn nested_kit_projects_and_preserves_only_the_grant_bound_to_the_selected_option() {
    let data = json!({"choices":[{
        "id":"outfit","min":1,"max":1,"equipment":true,"options":[
            {"id":"pouch","entry":{"target":"equipment.demo.pouch"}},
            {"id":"crate","choices":[{"id":"crate-contents","min":1,"max":1,"equipment":true,"options":[
                {"id":"ten","grants":[{"kind":"entry","entry":{"target":"equipment.demo.sample"},"quantity":10}]},
                {"id":"unbound","grants":[{"kind":"entry","entry":{"target":"equipment.demo.sample"},"quantity":10}]}
            ]}]}
        ]
    }]});
    assert!(validate_data("background", &data, "").is_empty());
    let path = "/choices/0/options/1/choices/0/options/0/grants/0/entry/target";
    let mut background = entry("background.demo.trader", data);
    let mut sample = entry("equipment.demo.sample", json!({}));
    sample.operational.provider = true;
    sample.selectable = false;
    background.operational.qualified_grants.insert(
        path.into(),
        BTreeMap::from([(sample.reference.entry_id.clone(), sample.reference.clone())]),
    );
    let mut input = BuilderInput {
        background: Some(background.reference.clone()),
        ..Default::default()
    };
    let catalog = [background, sample, entry("equipment.demo.pouch", json!({}))];
    let initial = evaluate(&catalog, &input);
    assert!(
        !initial
            .choices
            .iter()
            .any(|row| row.id.ends_with("/crate-contents"))
    );
    let outfit = choice(&initial, "/outfit").id.clone();
    select(&mut input, &outfit, &["crate"]);
    let incomplete = evaluate(&catalog, &input);
    assert_eq!(kind_count(&incomplete, "equipment.demo.sample"), 0);
    let contents = choice(&incomplete, "/crate-contents");
    let projected = contents.options.iter().find(|row| row.id == "ten").unwrap();
    assert!(projected.available);
    assert_eq!(
        projected.benefits[0].benefit,
        Benefit::Entry {
            entry: catalog[1].reference.clone(),
            quantity: 10
        }
    );
    assert!(!contents.options.iter().any(|row| row.id == "unbound"));
    let contents = contents.id.clone();
    select(&mut input, &contents, &["unbound"]);
    let rejected = evaluate(&catalog, &input);
    assert!(!rejected.retained_choices.contains_key(&contents));
    assert!(rejected.issues.iter().any(|issue| issue.path == contents));
    assert_eq!(kind_count(&rejected, "equipment.demo.sample"), 0);

    select(&mut input, &contents, &["ten"]);
    let accepted = evaluate(&catalog, &input);
    assert_eq!(kind_count(&accepted, "equipment.demo.sample"), 10);
    assert!(accepted.grants.iter().any(|grant| {
        grant.grant_path.as_deref() == Some(path)
            && matches!(&grant.benefit, Benefit::Entry { entry, quantity: 10 }
                if *entry == catalog[1].reference)
    }));

    select(&mut input, &outfit, &["pouch"]);
    let switched = evaluate(&catalog, &input);
    assert_eq!(kind_count(&switched, "equipment.demo.pouch"), 1);
    assert_eq!(kind_count(&switched, "equipment.demo.sample"), 0);
    assert!(!switched.retained_choices.contains_key(&contents));
}

#[test]
fn language_permission_reserves_one_option_and_preserves_the_confirmed_pair() {
    let data = json!({"choices":[
        {"id":"named-language","min":1,"max":1,"step":"proficiencies","options":[
            {"id":"astral","grants":[{"kind":"proficiency","entry":{"target":"language.demo.astral"}}]},
            {"id":"whisper","grants":[{"kind":"proficiency","entry":{"target":"language.demo.whisper"}}]}
        ]},
        {"id":"other-language","min":1,"max":1,"step":"proficiencies","options":[
            {"id":"common","grants":[{"kind":"proficiency","entry":{"target":"language.demo.common"}}]},
            {"id":"astral","requiresLanguagePermission":true,
             "grants":[{"kind":"proficiency","entry":{"target":"language.demo.astral"}}]},
            {"id":"whisper","requiresLanguagePermission":true,
             "grants":[{"kind":"proficiency","entry":{"target":"language.demo.whisper"}}]}
        ]}
    ]});
    assert!(validate_data("background", &data, "").is_empty());
    let mut wrong = data.clone();
    wrong["choices"][1]["options"][1]["grants"][0]["entry"]["target"] = json!("skill.demo.arcana");
    assert!(!validate_data("background", &wrong, "").is_empty());
    let background = entry("background.demo.wanderer", data);
    let mut input = BuilderInput {
        background: Some(background.reference.clone()),
        ..Default::default()
    };
    let catalog = [
        background,
        entry("language.demo.common", json!({})),
        entry("language.demo.astral", json!({})),
        entry("language.demo.whisper", json!({})),
    ];
    let initial = evaluate(&catalog, &input);
    let named = choice(&initial, "/named-language").id.clone();
    let other = choice(&initial, "/other-language").id.clone();
    assert_eq!(choice(&initial, "/other-language").options.len(), 1);
    select(&mut input, &named, &["common"]);
    assert!(
        !evaluate(&catalog, &input)
            .retained_choices
            .contains_key(&named)
    );
    select(&mut input, &named, &["astral"]);
    select(&mut input, &other, &["whisper"]);
    let denied = evaluate(&catalog, &input);
    assert!(!denied.retained_choices.contains_key(&other));
    assert!(denied.acquired_language_choices.is_empty());

    input.show_language_permission_candidates = true;
    let candidates = evaluate(&catalog, &input);
    let permissions = choice(&candidates, "/other-language")
        .options
        .iter()
        .filter_map(|row| row.language_permission.clone())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(permissions.len(), 2);
    assert!(!candidates.retained_choices.contains_key(&other));
    input.show_language_permission_candidates = false;
    input.language_choice_permissions = permissions;
    let accepted = evaluate(&catalog, &input);
    assert_eq!(accepted.retained_choices[&named], ["astral"]);
    assert_eq!(accepted.retained_choices[&other], ["whisper"]);
    assert_eq!(accepted.acquired_language_choices.len(), 1);

    select(&mut input, &other, &["astral"]);
    let duplicate = evaluate(&catalog, &input);
    assert!(
        duplicate
            .issues
            .iter()
            .any(|issue| issue.code == "duplicate_proficiency")
    );
    assert!(
        !duplicate.retained_choices.contains_key(&named)
            || !duplicate.retained_choices.contains_key(&other)
    );

    select(&mut input, &other, &["whisper"]);
    input.language_choice_permissions.clear();
    assert!(
        !evaluate(&catalog, &input)
            .retained_choices
            .contains_key(&other)
    );
    input.acquired_language_choices = accepted.acquired_language_choices;
    assert_eq!(
        evaluate_advancement(&catalog, &input, 1).retained_choices[&other],
        ["whisper"]
    );
    select(&mut input, &other, &["astral"]);
    assert!(
        !evaluate_advancement(&catalog, &input, 1)
            .retained_choices
            .contains_key(&other)
    );
}

#[test]
fn protected_groups_reject_ordinary_and_protected_options_with_the_same_id() {
    let ordinary = json!({"id":"pick","grants":[
        {"kind":"proficiency","entry":{"target":"language.demo.common"}}
    ]});
    let protected = json!({"id":"pick","requiresLanguagePermission":true,"grants":[
        {"kind":"proficiency","entry":{"target":"language.demo.astral"}}
    ]});
    let group = |options| json!({"id":"outer","min":1,"max":1,"options":options});
    for data in [
        json!({"choices":[group(vec![ordinary.clone(), protected.clone()])]}),
        json!({"choices":[group(vec![ordinary.clone(), json!({"id":"pick","choices":[{
            "id":"inner","min":1,"max":1,"options":[protected.clone()]
        }]})])]}),
        json!({"choices":[group(vec![json!({"id":"nest","choices":[{
            "id":"inner","min":1,"max":1,"options":[ordinary.clone(), protected.clone()]
        }]})])]}),
    ] {
        assert!(!validate_data("background", &data, "").is_empty());
        let nested = data["choices"][0]["options"][0]["id"] == "nest";
        let background = entry("background.demo.wanderer", data);
        let mut input = BuilderInput {
            background: Some(background.reference.clone()),
            show_language_permission_candidates: true,
            ..Default::default()
        };
        let catalog = [
            background,
            entry("language.demo.common", json!({})),
            entry("language.demo.astral", json!({})),
        ];
        if nested {
            let id = choice(&evaluate(&catalog, &input), "/outer").id.clone();
            select(&mut input, &id, &["nest"]);
        }
        let result = evaluate(&catalog, &input);
        assert!(
            result
                .issues
                .iter()
                .any(|issue| issue.code == "ambiguous_language_choice_options")
        );
        assert!(result.acquired_language_choices.is_empty());
        assert!(
            result
                .choices
                .iter()
                .flat_map(|group| &group.options)
                .all(|option| option.language_permission.is_none())
        );
    }
}

#[test]
fn language_permission_cannot_move_to_a_revised_ancestor_choice() {
    let background = entry(
        "background.demo.wanderer",
        json!({"choices":[{
            "id":"ancestry","min":1,"max":1,"options":[{"id":"grant","entry":{"target":"feature.demo.training"}}]
        }]}),
    );
    let feature = entry(
        "feature.demo.training",
        json!({"choices":[{
            "id":"language","min":1,"max":1,"step":"proficiencies","options":[
                {"id":"astral","requiresLanguagePermission":true,"grants":[
                    {"kind":"proficiency","entry":{"target":"language.demo.astral"}}
                ]}
            ]
        }]}),
    );
    let mut catalog = [
        background,
        feature,
        entry("language.demo.astral", json!({})),
    ];
    let mut input = BuilderInput {
        background: Some(catalog[0].reference.clone()),
        show_language_permission_candidates: true,
        ..Default::default()
    };
    let ancestry = choice(&evaluate(&catalog, &input), "/ancestry").id.clone();
    select(&mut input, &ancestry, &["grant"]);
    let candidates = evaluate(&catalog, &input);
    let permission = choice(&candidates, "/language").options[0]
        .language_permission
        .clone()
        .unwrap();
    let previous_scope = permission.choice_id.clone();
    assert!(
        previous_scope
            .split('/')
            .any(|part| part == catalog[0].reference.key())
    );
    input.language_choice_permissions.insert(permission);
    select(&mut input, &previous_scope, &["astral"]);
    assert_eq!(
        evaluate(&catalog, &input).acquired_language_choices.len(),
        1
    );
    catalog[0].reference.revision = 2;
    input.choices.clear();
    input.background = Some(catalog[0].reference.clone());
    let ancestry = choice(&evaluate(&catalog, &input), "/ancestry").id.clone();
    select(&mut input, &ancestry, &["grant"]);
    let changed = evaluate(&catalog, &input);
    let revised_scope = choice(&changed, "/language").id.clone();
    assert_ne!(revised_scope, previous_scope);
    select(&mut input, &revised_scope, &["astral"]);
    assert!(
        evaluate(&catalog, &input)
            .acquired_language_choices
            .is_empty()
    );
}

#[test]
fn a_fixed_package_is_granted_sealed_with_its_declared_quantity() {
    let target = "item.demo.paper";
    let data = json!({"fixedPackage":true,"grants":[
        {"kind":"entry","entry":{"target":target},"quantity":10}
    ]});
    assert!(validate_data("equipment", &data, "").is_empty());
    assert!(!validate_data("equipment", &json!({"fixedPackage":true}), "").is_empty());
    let mut invalid = data.clone();
    invalid["grants"][0]["entry"]["target"] = json!("currency.demo.gold");
    assert!(!validate_data("equipment", &invalid, "").is_empty());
    let package = entry("equipment.demo.parcel", data);
    let background = entry(
        "background.demo.courier",
        json!({"grants":[
            {"kind":"entry","entry":{"target":package.reference.entry_id},"quantity":2}
        ]}),
    );
    let input = BuilderInput {
        background: Some(background.reference.clone()),
        ..Default::default()
    };
    let result = evaluate(&[background, package, entry(target, json!({}))], &input);
    assert_eq!(kind_count(&result, "equipment.demo.parcel"), 2);
    assert_eq!(kind_count(&result, target), 0);
}
