use std::collections::BTreeMap;

use grimoria_compendium::builder::{
    AbilityAssignment, AbilityMethod, Benefit, BuilderInput, CatalogEntry, EntryRef, OriginRules,
    evaluate, evaluate_advancement,
};
use serde_json::{Value, json};

fn row(kind: &str, name: &str, data: Value) -> CatalogEntry {
    CatalogEntry {
        reference: EntryRef {
            pack_id: "example.origin".into(),
            pack_version: "1.0.0".into(),
            entry_id: format!("{kind}.origin.{name}"),
            revision: 1,
        },
        kind: kind.into(),
        name: name.into(),
        edition: match (kind, name) {
            ("background", "sailmaker") | ("species", "reedfolk") | ("lineage", "reed") => "2014",
            _ => "2024",
        }
        .into(),
        data,
        relations: Vec::new(),
        dependencies: BTreeMap::new(),
        selectable: true,
    }
}

fn modifier(ability: &str, value: u8) -> Value {
    json!({"stat": format!("ability.{ability}"), "operation": "add", "value": value})
}

fn allocation(id: &str, changes: &[(&str, u8)]) -> Value {
    let grants: Vec<_> = changes
        .iter()
        .map(
            |(ability, amount)| json!({"kind": "modifier", "modifier": modifier(ability, *amount)}),
        )
        .collect();
    json!({"id": id, "grants": grants})
}

fn modern_background() -> CatalogEntry {
    row(
        "background",
        "scribe",
        json!({
            "choices": [{
                "id": "ability-package", "min": 1, "max": 1,
                "options": [
                    {"id": "split", "choices": [{"id": "split", "min": 1, "max": 1, "options": [
                        allocation("strength-dexterity", &[("str", 2), ("dex", 1)]),
                        allocation("strength-wisdom", &[("str", 2), ("wis", 1)]),
                        allocation("dexterity-strength", &[("dex", 2), ("str", 1)]),
                        allocation("dexterity-wisdom", &[("dex", 2), ("wis", 1)]),
                        allocation("wisdom-strength", &[("wis", 2), ("str", 1)]),
                        allocation("wisdom-dexterity", &[("wis", 2), ("dex", 1)])
                    ]}]},
                    {"id": "spread", "choices": [{"id": "spread", "min": 1, "max": 1, "options": [
                        allocation("all", &[("str", 1), ("dex", 1), ("wis", 1)])
                    ]}]}
                ]
            }]
        }),
    )
}

fn character(
    catalog: &[CatalogEntry],
    species: &str,
    background: &str,
    strength: i32,
) -> BuilderInput {
    let reference = |name| {
        catalog
            .iter()
            .find(|row| row.name == name)
            .unwrap()
            .reference
            .clone()
    };
    BuilderInput {
        species: Some(reference(species)),
        background: Some(reference(background)),
        classes: vec![reference("delver")],
        abilities: Some(AbilityAssignment {
            method: AbilityMethod::PhysicalRolls,
            scores: [
                ("str", strength),
                ("dex", 12),
                ("con", 12),
                ("int", 12),
                ("wis", 12),
                ("cha", 12),
            ]
            .into_iter()
            .map(|(key, score)| (key.to_owned(), score))
            .collect(),
        }),
        ..Default::default()
    }
}

fn select(input: &mut BuilderInput, catalog: &[CatalogEntry], suffix: &str, option: &str) {
    let result = evaluate(catalog, input);
    let choice = result
        .choices
        .iter()
        .find(|row| row.id.ends_with(suffix))
        .unwrap();
    input
        .choices
        .insert(choice.id.clone(), vec![option.to_owned()]);
}

#[test]
fn modern_background_keeps_its_package_ids_and_suppresses_legacy_species_and_lineage_asi() {
    let mut catalog = vec![
        modern_background(),
        row("class", "delver", json!({"hitDie": "d8"})),
        row(
            "species",
            "reedfolk",
            json!({
                "modifiers": [modifier("str", 2)],
                "abilityOptions": [{"choose": 1, "abilities": ["dex", "wis"], "increase": 1}],
                "choices": [{
                    "id": "inheritance", "min": 1, "max": 1,
                    "options": [
                        {"id": "reed", "entry": {"target": "lineage.origin.reed"}, "grants": [
                            {"kind": "modifier", "modifier": modifier("dex", 1)}
                        ]},
                        {"id": "plain"}
                    ]
                }]
            }),
        ),
        row(
            "lineage",
            "reed",
            json!({
                "parent": {"target": "species.origin.reedfolk"},
                "modifiers": [modifier("wis", 2)],
                "choices": [{"id": "inherited-ability", "min": 1, "max": 1,
                    "options": [allocation("dexterity", &[("dex", 1)])]}],
                "traits": [{"target": "trait.origin.bright-eye"}]
            }),
        ),
        row(
            "trait",
            "bright-eye",
            json!({"modifiers": [modifier("int", 1)]}),
        ),
    ];
    let mut input = character(&catalog, "reedfolk", "scribe", 14);
    select(&mut input, &catalog, "/ability-package", "split");
    select(&mut input, &catalog, "/split", "strength-dexterity");
    select(&mut input, &catalog, "/inheritance", "reed");

    let result = evaluate(&catalog, &input);
    assert!(result.complete, "{:?}", result.issues);
    assert_eq!(result.stats.values["ability.str"].value, 16.0);
    assert_eq!(result.stats.values["ability.dex"].value, 13.0);
    assert_eq!(result.stats.values["ability.wis"].value, 12.0);
    assert_eq!(result.stats.values["ability.int"].value, 13.0);
    assert_eq!(
        result.stats.values["ability.str"].contributions[1]
            .source
            .as_ref(),
        input.background.as_ref()
    );

    catalog[2].edition = "2024".into();
    catalog[2].data = json!({});
    input
        .choices
        .retain(|key, _| !key.ends_with("/inheritance"));
    let result = evaluate(&catalog, &input);
    assert!(result.complete, "{:?}", result.issues);
    assert_eq!(result.stats.values["ability.str"].value, 16.0);
}

#[test]
fn origin_cap_does_not_limit_later_or_independent_ability_increases() {
    let catalog = [
        modern_background(),
        row(
            "class",
            "delver",
            json!({"hitDie": "d8", "modifiers": [modifier("str", 2)]}),
        ),
        row("species", "reedfolk", json!({})),
    ];
    let mut input = character(&catalog, "reedfolk", "scribe", 18);
    select(&mut input, &catalog, "/ability-package", "split");
    select(&mut input, &catalog, "/split", "strength-dexterity");
    let result = evaluate(&catalog, &input);
    assert!(result.complete, "{:?}", result.issues);
    assert_eq!(result.stats.values["ability.str"].value, 22.0);

    input
        .abilities
        .as_mut()
        .unwrap()
        .scores
        .insert("str".into(), 19);
    let result = evaluate(&catalog, &input);
    assert!(!result.complete);
    assert!(
        result
            .issues
            .iter()
            .any(|issue| issue.code == "origin_ability_cap")
    );
    assert!(
        !result
            .retained_choices
            .keys()
            .any(|key| key.ends_with("/split"))
    );
    let split = result
        .choices
        .iter()
        .find(|row| row.id.ends_with("/split"))
        .unwrap();
    let option = |id| split.options.iter().find(|option| option.id == id).unwrap();
    assert!(!option("strength-dexterity").available);
    assert!(option("dexterity-strength").available);
}

#[test]
fn legacy_background_offers_all_six_abilities_and_only_selectable_origin_feats() {
    let mut catalog = [
        row("background", "sailmaker", json!({})),
        row("class", "delver", json!({"hitDie": "d8"})),
        row("species", "newfolk", json!({})),
        row("feat", "old-tale", json!({"category": "O"})),
        row("feat", "unseen", json!({"category": "origin"})),
        row("feat", "general", json!({"category": "G"})),
    ];
    catalog[4].selectable = false;
    let mut input = character(&catalog, "newfolk", "sailmaker", 17);
    let initial = evaluate(&catalog, &input);
    let origin = initial
        .choices
        .iter()
        .find(|choice| choice.id.ends_with("/origin-ability-increases"))
        .unwrap();
    assert_eq!(origin.options.len(), 50);
    let triple = origin
        .options
        .iter()
        .find(|option| option.id == "con-1-int-1-cha-1")
        .unwrap();
    input
        .choices
        .insert(origin.id.clone(), vec![triple.id.clone()]);
    let feat = initial
        .choices
        .iter()
        .find(|choice| choice.id.ends_with("/origin-feat"))
        .unwrap();
    assert_eq!(feat.options.len(), 1);
    assert_eq!(feat.options[0].entry.as_ref(), Some(&catalog[3].reference));
    input
        .choices
        .insert(feat.id.clone(), vec![feat.options[0].id.clone()]);
    let result = evaluate(&catalog, &input);
    assert!(result.complete, "{:?}", result.issues);
    assert_eq!(result.stats.values["ability.cha"].value, 13.0);
    assert!(result.grants.iter().any(|grant|
        grant.source == catalog[0].reference
            && matches!(&grant.benefit, Benefit::Entry { entry, .. } if *entry == catalog[3].reference)
    ));

    catalog[2].edition = "2014".into();
    catalog[2].data = json!({"modifiers": [modifier("str", 2)]});
    let result = evaluate(&catalog, &input);
    assert!(result.complete, "{:?}", result.issues);
    assert_eq!(result.stats.values["ability.str"].value, 17.0);

    // A campaign can update the feat pack before this active sheet advances.
    let mut updated = catalog[3].clone();
    updated.reference.pack_version = "2.0.0".into();
    catalog[3].selectable = false;
    let mut versioned = catalog.to_vec();
    versioned.push(updated);
    input.classes.push(input.classes[0].clone());
    let result = evaluate_advancement(&versioned, &input, 1);
    assert!(result.complete, "{:?}", result.issues);
    assert_eq!(result.retained_choices, input.choices);
    assert!(result.references.contains(&catalog[3].reference));
    assert!(!result.references.contains(&versioned[6].reference));
}

#[test]
fn legacy_background_keeps_a_feat_provided_by_its_required_choice() {
    let catalog = [
        row(
            "background",
            "sailmaker",
            json!({
                "modifiers": [modifier("dex", 1)],
                "choices": [{"id": "craft-order", "min": 1, "max": 1, "options": [
                    {"id": "tide", "grants": [{"kind": "entry", "entry": {"target": "feat.origin.tide"}}]},
                    {"id": "star", "entry": {"target": "feat.origin.star"}}
                ]}]
            }),
        ),
        row("class", "delver", json!({"hitDie": "d8"})),
        row("species", "newfolk", json!({})),
        row("feat", "tide", json!({"modifiers": [modifier("str", 2)]})),
        row("feat", "star", json!({})),
        row("feat", "old-tale", json!({"category": "O"})),
    ];
    let mut input = character(&catalog, "newfolk", "sailmaker", 18);
    select(&mut input, &catalog, "/craft-order", "tide");
    let result = evaluate(&catalog, &input);
    assert!(result.complete, "{:?}", result.issues);
    assert!(
        !result
            .choices
            .iter()
            .any(|choice| choice.id.contains("/origin-"))
    );
    assert_eq!(result.stats.values["ability.str"].value, 20.0);
    assert_eq!(result.stats.values["ability.dex"].value, 13.0);

    input
        .abilities
        .as_mut()
        .unwrap()
        .scores
        .insert("dex".into(), 20);
    assert!(
        evaluate(&catalog, &input)
            .issues
            .iter()
            .any(|issue| issue.code == "origin_ability_cap")
    );
}

#[test]
fn malformed_modern_allocation_cannot_stack_increases_on_the_same_ability() {
    let mut modern = modern_background();
    modern.data["choices"][0]["options"][0]["choices"][0]["options"][0] =
        allocation("strength-dexterity", &[("str", 2), ("str", 1)]);
    let catalog = [
        modern,
        row("class", "delver", json!({"hitDie": "d8"})),
        row("species", "newfolk", json!({})),
    ];
    let input = character(&catalog, "newfolk", "scribe", 14);
    let result = evaluate(&catalog, &input);
    assert!(!result.complete);
    assert!(
        result
            .issues
            .iter()
            .any(|issue| issue.code == "invalid_origin_ability_allocation")
    );
}

#[test]
fn origin_recalculation_retires_prior_legacy_only_selection_from_a_guided_draft() {
    let catalog = [
        modern_background(),
        row("class", "delver", json!({"hitDie": "d8"})),
        row(
            "species",
            "reedfolk",
            json!({
                "abilityOptions": [{"choose": 1, "abilities": ["str", "wis"], "increase": 2}],
            }),
        ),
    ];
    let mut input = character(&catalog, "reedfolk", "scribe", 14);
    input.origin_rules = OriginRules::Historical;
    select(&mut input, &catalog, "/ability-increase-1", "str");
    select(&mut input, &catalog, "/ability-package", "spread");
    select(&mut input, &catalog, "/spread", "all");
    let historical = evaluate(&catalog, &input);
    assert!(historical.complete, "{:?}", historical.issues);
    assert_eq!(historical.stats.values["ability.str"].value, 17.0);

    input.origin_rules = OriginRules::Compatibility2024;
    let draft = evaluate(&catalog, &input);
    assert!(draft.complete, "{:?}", draft.issues);
    assert!(draft.origin_choices_need_review);
    assert_eq!(draft.retained_choices.len(), 2);
    assert_eq!(draft.stats.values["ability.str"].value, 15.0);
    assert_eq!(draft.stats.values["ability.wis"].value, 13.0);

    input.origin_rules = OriginRules::Historical;
    input.classes.push(input.classes[0].clone());
    let advancement = evaluate_advancement(&catalog, &input, 1);
    assert!(advancement.complete, "{:?}", advancement.issues);
    assert_eq!(advancement.retained_choices, input.choices);
    assert!(!advancement.origin_choices_need_review);
    assert_eq!(advancement.stats.values["ability.str"].value, 17.0);

    input.origin_rules = OriginRules::Compatibility2024;
    input.choices = draft.retained_choices;
    let advancement = evaluate_advancement(&catalog, &input, 1);
    assert!(advancement.complete, "{:?}", advancement.issues);
    assert_eq!(advancement.stats.values["ability.str"].value, 15.0);
}

#[test]
fn advancement_preserves_transcribed_scores_and_applies_only_new_increases() {
    let catalog = [
        row("background", "sailmaker", json!({})),
        row(
            "class",
            "delver",
            json!({"hitDie": "d8", "levels": [{
                "level": 2, "modifiers": [modifier("str", 2)]
            }]}),
        ),
        row(
            "species",
            "reedfolk",
            json!({"modifiers": [modifier("str", 2)]}),
        ),
    ];
    let mut input = character(&catalog, "reedfolk", "sailmaker", 18);
    input.abilities = None;
    input.transcribed_scores.insert("str".into(), 21);
    input.classes.push(input.classes[0].clone());
    let result = evaluate_advancement(&catalog, &input, 1);
    assert!(result.complete, "{:?}", result.issues);
    assert!(result.choices.is_empty());
    assert_eq!(result.stats.values["ability.str"].base, 21.0);
    assert_eq!(result.stats.values["ability.str"].value, 23.0);
}

#[test]
fn legacy_background_reports_when_no_origin_feat_is_available_at_creation() {
    let mut catalog = [
        row("background", "sailmaker", json!({})),
        row("class", "delver", json!({"hitDie": "d8"})),
        row("species", "newfolk", json!({})),
        row("feat", "old-tale", json!({"category": "origin"})),
        row("feat", "general", json!({"category": "G"})),
    ];
    catalog[3].selectable = false;
    let mut input = character(&catalog, "newfolk", "sailmaker", 17);
    select(
        &mut input,
        &catalog,
        "/origin-ability-increases",
        "str-2-dex-1",
    );
    let result = evaluate(&catalog, &input);
    assert!(!result.complete);
    let feat = result
        .choices
        .iter()
        .find(|row| row.id.ends_with("/origin-feat"))
        .unwrap();
    assert!(feat.options.is_empty());
    assert_eq!(result.issues.len(), 1);
    assert_eq!(result.issues[0].path, feat.id);
    assert_eq!(result.issues[0].code, "origin_feat_unavailable");
}
