use std::collections::BTreeMap;

use grimoria_compendium::{
    Relation,
    builder::{
        AbilityAssignment, AbilityMethod, Benefit, BuilderInput, BuilderResult, CatalogEntry,
        ChoiceOptionView, ChoiceView, EntryRef, OriginRules, ProficiencyRank,
        TranscribedProficiencies, evaluate, evaluate_advancement,
    },
    domain_schema::validate_data,
};
use serde_json::{Value, json};

fn row(id: &str, data: Value) -> CatalogEntry {
    CatalogEntry {
        reference: EntryRef {
            pack_id: "demo.core".into(),
            pack_version: "1.1.0".into(),
            entry_id: id.into(),
            revision: 1,
        },
        kind: id.split('.').next().unwrap().into(),
        name: id.rsplit('.').next().unwrap().into(),
        edition: "2024".into(),
        data,
        relations: Vec::new(),
        dependencies: BTreeMap::new(),
        homebrew: false,
        selectable: true,
        operational: Default::default(),
    }
}

fn proficiency(id: &str) -> Value {
    json!({"kind":"proficiency","entry":{"target":id}})
}

fn choice<'a>(result: &'a BuilderResult, id: &str) -> &'a ChoiceView {
    result
        .choices
        .iter()
        .find(|row| row.id.ends_with(&format!("/{id}")))
        .unwrap()
}

fn select(input: &mut BuilderInput, result: &BuilderResult, group: &str, options: &[&str]) {
    input.choices.insert(
        choice(result, group).id.clone(),
        options.iter().map(|id| (*id).into()).collect(),
    );
}

#[test]
fn fixed_and_equivalent_proficiencies_win_before_distinct_selection_quotas() {
    let mut alias = row("skill.demo.climbing", json!({"ability":"str"}));
    alias.relations.push(Relation {
        kind: "equivalentTo".into(),
        target: "skill.demo.athletics".into(),
    });
    let species = row(
        "species.demo.traveller",
        json!({"choices":[{
            "id":"species-skills","min":2,"max":2,"options":[
                {"id":"a-climbing","grants":[proficiency("skill.demo.climbing")]},
                {"id":"b-stealth","grants":[proficiency("skill.demo.stealth")]},
                {"id":"c-stealth","grants":[proficiency("skill.demo.stealth")]},
                {"id":"d-nature","entry":{"target":"skill.demo.nature"}}
            ]
        }]}),
    );
    let class = row(
        "class.demo.explorer",
        json!({
            "grants":[proficiency("skill.demo.athletics")],
            "choices":[{"id":"class-skills","min":1,"max":1,"options":[
                {"id":"stealth","grants":[proficiency("skill.demo.stealth")]},
                {"id":"nature","entry":{"target":"skill.demo.nature"}}
            ]}]
        }),
    );
    let background = row(
        "background.demo.guide",
        json!({"grants":[proficiency("skill.demo.athletics")] }),
    );
    let mut input = BuilderInput {
        species: Some(species.reference.clone()),
        classes: vec![class.reference.clone()],
        ..Default::default()
    };
    let mut catalog = vec![species, class, background.clone(), alias];
    for id in ["athletics", "stealth", "nature"] {
        catalog.push(row(&format!("skill.demo.{id}"), json!({"ability":"str"})));
    }
    let initial = evaluate(&catalog, &input);
    let species_group = choice(&initial, "species-skills");
    assert!(
        !species_group
            .options
            .iter()
            .find(|option| option.id == "a-climbing")
            .unwrap()
            .available
    );
    select(
        &mut input,
        &initial,
        "species-skills",
        &["c-stealth", "b-stealth"],
    );
    select(&mut input, &initial, "class-skills", &["stealth"]);
    input.background = Some(background.reference);
    let first = evaluate(&catalog, &input);
    let retained_count = first.retained_choices.values().map(Vec::len).sum::<usize>();
    assert_eq!(retained_count, 1);
    assert!(
        first
            .issues
            .iter()
            .any(|issue| issue.code == "duplicate_proficiency")
    );
    let athletics = first
        .stats
        .proficiencies
        .iter()
        .find(|entry| entry.key == "skill.demo.athletics")
        .unwrap();
    assert_eq!(athletics.sources.len(), 2);
    catalog.reverse();
    input.choices.get_mut(&species_group.id).unwrap().reverse();
    assert_eq!(
        evaluate(&catalog, &input).retained_choices,
        first.retained_choices
    );
    let past = evaluate_advancement(&catalog, &input, 1);
    assert_eq!(
        past.retained_choices.values().map(Vec::len).sum::<usize>(),
        3
    );
}

#[test]
fn authorized_language_rule_replaces_only_marked_legacy_defaults() {
    let common = proficiency("language.demo.common");
    let legacy_default = json!({"id":"legacy-default","min":1,"max":1,"options":[
        {"id":"old", "grants":[proficiency("language.demo.rare")]}
    ]});
    let mut species = row(
        "species.demo.reader",
        json!({
            "legacyDefaultLanguages":{"entries":[{"target":"language.demo.common"}],"choices":["legacy-default"]},
            "grants":[common, proficiency("language.demo.secret")], "choices":[legacy_default]
        }),
    );
    species.edition = "2014".into();
    let rule = row(
        "rule.demo.character-languages",
        json!({
            "characterLanguages":"2024", "grants":[common], "choices":[{
                "id":"standard-languages", "step":"proficiencies", "min":2,"max":2,"options":[
                    {"id":"trade","grants":[proficiency("language.demo.trade")]},
                    {"id":"forest","grants":[proficiency("language.demo.forest")]},
                    {"id":"hidden","grants":[proficiency("language.demo.hidden")]}
                ]
            }]
        }),
    );
    assert!(validate_data("rule", &rule.data, "").is_empty());
    assert!(validate_data("species", &species.data, "").is_empty());
    let mut input = BuilderInput {
        species: Some(species.reference.clone()),
        ..Default::default()
    };
    let mut catalog = vec![species.clone(), rule.clone()];
    for id in ["common", "secret", "rare", "trade", "forest", "hidden"] {
        let mut language = row(&format!("language.demo.{id}"), json!({}));
        language.selectable = id != "hidden";
        catalog.push(language);
    }
    let preview = evaluate(&catalog, &input);
    assert_eq!(preview.choices.len(), 1);
    assert_eq!(choice(&preview, "standard-languages").options.len(), 2);
    let sources = &preview.stats.proficiencies;
    assert_eq!(
        sources
            .iter()
            .find(|row| row.key == "language.demo.common")
            .unwrap()
            .sources,
        vec![rule.reference]
    );
    assert_eq!(
        sources
            .iter()
            .find(|row| row.key == "language.demo.secret")
            .unwrap()
            .sources,
        vec![species.reference.clone()]
    );
    select(
        &mut input,
        &preview,
        "standard-languages",
        &["trade", "hidden"],
    );
    assert_eq!(
        evaluate(&catalog, &input)
            .retained_choices
            .values()
            .next()
            .unwrap(),
        &vec!["trade"]
    );
    input.origin_rules = OriginRules::Historical;
    input.choices.clear();
    let historical = evaluate(&catalog, &input);
    assert_eq!(historical.choices.len(), 1);
    assert!(choice(&historical, "legacy-default").options[0].available);
    assert_eq!(
        historical
            .stats
            .proficiencies
            .iter()
            .find(|row| row.key == "language.demo.common")
            .unwrap()
            .sources,
        vec![species.reference]
    );
}

#[test]
fn specialization_is_earned_only_from_prior_competence_and_available_catalog() {
    let class = row(
        "class.demo.pathfinder",
        json!({
            "hitDie": "d10",
            "multiclassGrants":[proficiency("proficiency.demo.training"),proficiency("skill.demo.navigate"),
                proficiency("skill.demo.balance"), proficiency("skill.demo.trace")],
            "levels":[
                {"level":1,"features":[{"target":"feature.demo.weapon-training"}]},
                {"level":2,"choices":[{"id":"expertise-first","min":1,"max":1,"selection":{"kind":"skillExpertise"}}]},
                {"level":9,"choices":[{"id":"expertise-later","min":2,"max":2,"selection":{"kind":"skillExpertise"}}]}
            ]
        }),
    );
    assert!(validate_data("class", &class.data, "").is_empty());
    let other = row("class.demo.diver", json!({"hitDie":"d8"}));
    let mut input = BuilderInput {
        classes: std::iter::once(other.reference.clone())
            .chain(std::iter::repeat_n(class.reference.clone(), 9))
            .collect(),
        abilities: Some(AbilityAssignment {
            method: AbilityMethod::StandardArray,
            scores: ["str", "dex", "con", "int", "wis", "cha"]
                .into_iter()
                .zip([15, 14, 13, 12, 10, 8])
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        }),
        ..Default::default()
    };
    let catalog = vec![
        class.clone(),
        other,
        row(
            "feature.demo.weapon-training",
            json!({"choices":[
                {"id":"weapon-mastery","min":2,"max":2,"selection":{"kind":"weaponMastery"}}
            ]}),
        ),
        row(
            "proficiency.demo.training",
            json!({"category":"weapon","weaponCategories":["simple"]}),
        ),
        row(
            "weapon.demo.sling",
            json!({"category":"simple","mastery":{"target":"feature.demo.push"}}),
        ),
        row(
            "weapon.demo.club",
            json!({"category":"simple","mastery":{"target":"feature.demo.push"}}),
        ),
        row(
            "weapon.demo.bow",
            json!({"category":"martial","mastery":{"target":"feature.demo.push"}}),
        ),
        row("feature.demo.push", json!({})),
        row("skill.demo.navigate", json!({"ability":"wis"})),
        row("skill.demo.gamble", json!({"ability":"wis"})),
        row("skill.demo.balance", json!({"ability":"wis"})),
        row("skill.demo.trace", json!({"ability":"wis"})),
    ];
    let initial = evaluate(&catalog, &input);
    assert_eq!(choice(&initial, "weapon-mastery").level, 2);
    assert_eq!(choice(&initial, "expertise-first").level, 3);
    assert_eq!(choice(&initial, "expertise-later").level, 10);
    let option_id = |group, suffix| -> String {
        choice(&initial, group)
            .options
            .iter()
            .find(|option| {
                option
                    .entry
                    .as_ref()
                    .is_some_and(|entry| entry.entry_id.ends_with(suffix))
            })
            .unwrap()
            .id
            .clone()
    };
    let sling = option_id("weapon-mastery", ".sling");
    let club = option_id("weapon-mastery", ".club");
    let bow = option_id("weapon-mastery", ".bow");
    let navigate = option_id("expertise-first", ".navigate");
    let gamble = option_id("expertise-first", ".gamble");
    assert!(
        !choice(&initial, "weapon-mastery")
            .options
            .iter()
            .find(|option| option.id == bow)
            .unwrap()
            .available
    );
    assert!(
        !choice(&initial, "expertise-first")
            .options
            .iter()
            .find(|option| option.id == gamble)
            .unwrap()
            .available
    );
    select(&mut input, &initial, "weapon-mastery", &[&sling, &club]);
    select(&mut input, &initial, "expertise-first", &[&navigate]);
    select(&mut input, &initial, "expertise-later", &[&navigate]);
    let result = evaluate(&catalog, &input);
    assert!(
        !result
            .retained_choices
            .contains_key(&choice(&result, "expertise-later").id)
    );
    assert_eq!(
        choice(&result, "expertise-first").step,
        grimoria_compendium::builder::ChoiceStep::Proficiencies
    );
    assert_eq!(
        choice(&result, "weapon-mastery").step,
        grimoria_compendium::builder::ChoiceStep::Options
    );
    assert!(!choice(&result, "weapon-mastery").equipment);
    let statistics = serde_json::to_value(&result.stats).unwrap();
    assert_eq!(statistics["weaponMasteries"].as_array().unwrap().len(), 2);
    assert_eq!(
        statistics["weaponMasteries"][0]["mastery"]["entryId"],
        "feature.demo.push"
    );
    assert_eq!(statistics["values"]["skill.demo.navigate"]["value"], 8.0);
    assert_eq!(
        statistics["proficiencies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["key"] == "skill.demo.navigate")
            .unwrap()["expertiseSources"][0],
        json!(class.reference)
    );
    assert!(result.grants.iter().all(|grant| {
        !matches!(&grant.benefit, grimoria_compendium::builder::Benefit::Entry { entry, .. } if entry.entry_id.starts_with("weapon."))
    }));
    let balance = option_id("expertise-later", ".balance");
    let trace = option_id("expertise-later", ".trace");
    select(&mut input, &initial, "expertise-later", &[&balance, &trace]);
    let result = evaluate(&catalog, &input);
    assert_eq!(
        result.retained_choices[&choice(&result, "expertise-later").id],
        [balance, trace]
    );
    assert_eq!(result.stats.values["skill.demo.balance"].value, 8.0);
}

#[test]
fn a_competing_choice_is_restored_when_its_winner_loses_a_prerequisite() {
    let species = row(
        "species.demo.traveller",
        json!({"choices":[
            {"id":"permit","min":0,"max":1,"options":[
                {"id":"permit","grants":[proficiency("skill.demo.athletics"), {"kind":"entry","entry":{"target":"trait.demo.permit"}}]}
            ]},
            {"id":"native","min":0,"max":1,"options":[
                {"id":"words","grants":[proficiency("language.demo.words")]}
            ]}
        ]}),
    );
    let background = row(
        "background.demo.adventurer",
        json!({"choices":[{
            "id":"study","min":0,"max":1,"options":[{"id":"words","grants":[proficiency("language.demo.words")],
                "prerequisites":[{"kind":"entry","entry":{"target":"trait.demo.permit"}}]}]
        }]}),
    );
    let class = row(
        "class.demo.explorer",
        json!({"grants":[proficiency("skill.demo.athletics")]}),
    );
    let mut input = BuilderInput {
        species: Some(species.reference.clone()),
        background: Some(background.reference.clone()),
        classes: vec![class.reference.clone()],
        ..Default::default()
    };
    let catalog = [
        species,
        background,
        class,
        row("trait.demo.permit", json!({})),
        row("skill.demo.athletics", json!({})),
        row("language.demo.words", json!({})),
    ];
    let initial = evaluate(&catalog, &input);
    select(&mut input, &initial, "permit", &["permit"]);
    select(&mut input, &initial, "native", &["words"]);
    select(&mut input, &initial, "study", &["words"]);
    let result = evaluate(&catalog, &input);
    assert!(
        !result
            .retained_choices
            .contains_key(&choice(&result, "permit").id)
    );
    assert!(
        !result
            .retained_choices
            .contains_key(&choice(&result, "study").id)
    );
    assert_eq!(
        result.retained_choices.get(&choice(&result, "native").id),
        Some(&vec!["words".into()])
    );
}

#[test]
fn a_later_fixed_acquisition_reserves_the_training_of_a_shared_feature() {
    let feature = row(
        "feature.demo.academy",
        json!({"grants":[proficiency("skill.demo.athletics")]}),
    );
    let species = row(
        "species.demo.traveller",
        json!({"choices":[{
            "id":"training","min":1,"max":1,"options":[
                {"id":"academy","entry":{"target":"feature.demo.academy"}},
                {"id":"nature","entry":{"target":"skill.demo.nature"}}
            ]
        }]}),
    );
    let class = row(
        "class.demo.explorer",
        json!({"features":[{"target":"feature.demo.academy"}]}),
    );
    let mut input = BuilderInput {
        species: Some(species.reference.clone()),
        classes: vec![class.reference.clone()],
        ..Default::default()
    };
    let catalog = [
        species,
        class,
        feature.clone(),
        row("skill.demo.athletics", json!({})),
        row("skill.demo.nature", json!({})),
    ];
    let initial = evaluate(&catalog, &input);
    select(&mut input, &initial, "training", &["academy"]);
    let result = evaluate(&catalog, &input);
    assert!(
        !result
            .retained_choices
            .contains_key(&choice(&result, "training").id)
    );
    assert!(
        result
            .issues
            .iter()
            .any(|issue| issue.code == "duplicate_proficiency")
    );
    assert_eq!(result.stats.proficiencies[0].sources, [feature.reference]);
}

#[test]
fn distinct_feature_choices_keep_fixed_training_and_provenance_in_either_class_order() {
    let martial = "proficiency.demo.martial-weapons";
    let medium = "proficiency.demo.medium-armor";
    let heavy = "proficiency.demo.heavy-armor";
    let bulwark = row(
        "feature.demo.bulwark",
        json!({"grants":[proficiency(martial),proficiency(heavy)]}),
    );
    let scout = row(
        "feature.demo.scout",
        json!({"grants":[proficiency(martial),proficiency(medium)]}),
    );
    let explicit_prerequisite = row(
        "feature.demo.sage",
        json!({"prerequisites":[{"kind":"ability","ability":"wis","minimum":20}],
               "grants":[proficiency(martial),proficiency(medium)]}),
    );
    let order = |id: &str, feature: &CatalogEntry| {
        json!({"id":id,"min":1,"max":1,"options":[
            {"id":"training","entry":{"target":feature.reference.entry_id}},
            {"id":"sage","entry":{"target":explicit_prerequisite.reference.entry_id}}
        ]})
    };
    let defender_order = row(
        "feature.demo.defender-order",
        json!({"choices":[order("defender-order",&bulwark),
        {"id":"extra-weapon","min":0,"max":1,"options":[
            {"id":"martial","grants":[proficiency(martial)]}
        ]}]}),
    );
    let explorer_order = row(
        "feature.demo.explorer-order",
        json!({"choices":[order("explorer-order",&scout)]}),
    );
    let defender = row(
        "class.demo.defender",
        json!({"hitDie":"d10","multiclassGrants":[proficiency(medium)],
               "levels":[{"level":1,"grants":[proficiency(medium)],
               "features":[{"target":defender_order.reference.entry_id}]}]}),
    );
    let explorer = row(
        "class.demo.explorer",
        json!({"hitDie":"d8","levels":[{"level":1,
               "features":[{"target":explorer_order.reference.entry_id}]}]}),
    );
    let catalog = [
        defender.clone(),
        explorer.clone(),
        defender_order,
        explorer_order,
        bulwark.clone(),
        scout.clone(),
        explicit_prerequisite,
        row(martial, json!({})),
        row(medium, json!({})),
        row(heavy, json!({})),
    ];
    for (first, second, first_group, second_group, first_feature, second_feature) in [
        (
            &defender,
            &explorer,
            "defender-order",
            "explorer-order",
            &bulwark,
            &scout,
        ),
        (
            &explorer,
            &defender,
            "explorer-order",
            "defender-order",
            &scout,
            &bulwark,
        ),
    ] {
        let mut input = BuilderInput {
            classes: vec![first.reference.clone()],
            ..Default::default()
        };
        let initial = evaluate(&catalog, &input);
        select(&mut input, &initial, first_group, &["training"]);
        input.classes.push(second.reference.clone());
        let preview = evaluate_advancement(&catalog, &input, 1);
        assert!(option(&preview, second_group, "training").available);
        assert!(
            option(&preview, second_group, "sage")
                .issues
                .iter()
                .any(|issue| issue.code == "prerequisite")
        );
        select(&mut input, &preview, second_group, &["training"]);

        for result in [
            evaluate(&catalog, &input),
            evaluate_advancement(&catalog, &input, 1),
        ] {
            assert_eq!(result.retained_choices, input.choices);
            let proficiencies = &result.stats.proficiencies;
            let row = |id| proficiencies.iter().find(|row| row.key == id).unwrap();
            assert_eq!(proficiencies.len(), 3);
            let mut martial_sources = [
                first_feature.reference.clone(),
                second_feature.reference.clone(),
            ];
            martial_sources.sort();
            assert_eq!(row(martial).sources, martial_sources);
            assert_eq!(row(heavy).sources, [bulwark.reference.clone()]);
            assert!(row(medium).sources.contains(&scout.reference));
            let grant = result
                .grants
                .iter()
                .find(|entry| {
                    matches!(&entry.benefit, Benefit::Proficiency { entry } if entry.entry_id == martial)
                })
                .unwrap();
            assert_eq!(
                (grant.source.clone(), grant.level),
                (first_feature.reference.clone(), 1)
            );
            assert_eq!(grant.also_granted_by.len(), 1);
            assert_eq!(
                (
                    grant.also_granted_by[0].source.clone(),
                    grant.also_granted_by[0].level
                ),
                (second_feature.reference.clone(), 2)
            );
        }

        let qualified = evaluate(&catalog, &input);
        select(&mut input, &qualified, "extra-weapon", &["martial"]);
        let rejected = evaluate(&catalog, &input);
        let extra = choice(&rejected, "extra-weapon");
        assert!(!rejected.retained_choices.contains_key(&extra.id));
        assert!(
            rejected
                .issues
                .iter()
                .any(|issue| issue.path == extra.id && issue.code == "duplicate_proficiency")
        );
        assert_eq!(rejected.retained_choices, qualified.retained_choices);
    }
}

#[test]
fn a_pinned_competence_reserves_the_same_catalog_identity_after_release_upgrade() {
    let mut species = row(
        "species.demo.traveller",
        json!({"grants":[proficiency("skill.demo.athletics")] }),
    );
    species.reference.pack_version = "1.0.0".into();
    species.selectable = false;
    let mut old_skill = row("skill.demo.athletics", json!({"ability":"str"}));
    old_skill.reference.pack_version = "1.0.0".into();
    old_skill.selectable = false;
    let mut current_skill = row("skill.demo.athletics", json!({"ability":"str"}));
    current_skill.reference.revision = 2;
    let first_class = row("class.demo.diver", json!({"hitDie":"d8"}));
    let dual_class = row(
        "class.demo.explorer",
        json!({
            "hitDie":"d10", "multiclassChoices":[{"id":"training","min":1,"max":1,"options":[
                {"id":"athletics","grants":[proficiency("skill.demo.athletics")]},
                {"id":"nature","entry":{"target":"skill.demo.nature"}}
            ]}]
        }),
    );
    let mut input = BuilderInput {
        species: Some(species.reference.clone()),
        classes: vec![first_class.reference.clone(), dual_class.reference.clone()],
        ..Default::default()
    };
    let catalog = [
        species,
        old_skill,
        current_skill,
        first_class,
        dual_class,
        row("skill.demo.nature", json!({})),
    ];
    let initial = evaluate_advancement(&catalog, &input, 1);
    select(&mut input, &initial, "training", &["athletics"]);
    let result = evaluate_advancement(&catalog, &input, 1);
    assert!(
        !result
            .retained_choices
            .contains_key(&choice(&result, "training").id)
    );
    assert!(
        result
            .issues
            .iter()
            .any(|issue| issue.code == "duplicate_proficiency")
    );
}

#[test]
fn aliases_cannot_make_an_unfillable_quota_look_complete() {
    let species = row(
        "species.demo.traveller",
        json!({"choices":[{
            "id":"training","min":2,"max":2,"options":[
                {"id":"first","grants":[proficiency("skill.demo.athletics")]},
                {"id":"second","grants":[proficiency("skill.demo.athletics")]}
            ]
        }]}),
    );
    let input = BuilderInput {
        species: Some(species.reference.clone()),
        ..Default::default()
    };
    let catalog = [species, row("skill.demo.athletics", json!({}))];
    let result = evaluate(&catalog, &input);
    let training = choice(&result, "training");
    assert!(
        result
            .issues
            .iter()
            .any(|issue| issue.path == training.id
                && issue.code == "proficiency_options_unavailable")
    );
}

#[test]
fn unselected_proficiency_benefits_project_the_same_category_as_selected_ones() {
    let species = row(
        "species.demo.traveller",
        json!({"choices":[{
            "id":"training","min":1,"max":1,"options":[
                {"id":"first","grants":[proficiency("proficiency.demo.distilling")]}
            ]
        }]}),
    );
    let mut input = BuilderInput {
        species: Some(species.reference.clone()),
        ..Default::default()
    };
    let catalog = [
        species,
        row(
            "proficiency.demo.distilling",
            json!({"category":"artisan-tool"}),
        ),
    ];
    let category = |result: &BuilderResult| {
        serde_json::to_value(&choice(result, "training").options[0].benefits[0]).unwrap()["proficiencyCategory"].clone()
    };
    let preview = evaluate(&catalog, &input);
    assert_eq!(category(&preview), "artisan-tool");
    select(&mut input, &preview, "training", &["first"]);
    assert_eq!(category(&evaluate(&catalog, &input)), "artisan-tool");
}

fn skill_training_fixture() -> (Vec<CatalogEntry>, BuilderInput) {
    let class = row(
        "class.demo.scholar",
        json!({
            "hitDie":"d8",
            "grants":[proficiency("skill.demo.history")],
            "levels":[
                {"level":2,"choices":[
                    {"id":"conditional","min":1,"max":1,"options":[
                        {"id":"arcana","grants":[{"kind":"proficiencyOrExpertise","entry":{"target":"skill.demo.arcana"}}]},
                        {"id":"history","grants":[{"kind":"proficiencyOrExpertise","entry":{"target":"skill.demo.history"}}]},
                        {"id":"nature","grants":[{"kind":"proficiencyOrExpertise","entry":{"target":"skill.demo.nature"}}]},
                        {"id":"religion","grants":[{"kind":"proficiencyOrExpertise","entry":{"target":"skill.demo.religion"}}]}
                    ]},
                    {"id":"ordinary","min":0,"max":1,"options":[
                        {"id":"arcana","entry":{"target":"skill.demo.arcana"}}
                    ]}
                ]},
                {"level":3,"choices":[
                    {"id":"expertise","min":1,"max":1,"selection":{"kind":"skillExpertise"}}
                ]}
            ]
        }),
    );
    assert!(validate_data("class", &class.data, "").is_empty());
    let mut invalid = class.data.clone();
    invalid["levels"][0]["choices"][0]["options"][0]["grants"][0]["entry"]["target"] =
        json!("proficiency.demo.arcana");
    assert!(!validate_data("class", &invalid, "").is_empty());
    let input = BuilderInput {
        classes: vec![class.reference.clone(); 2],
        ..Default::default()
    };
    let mut catalog = vec![class];
    for skill in ["arcana", "history", "nature", "religion"] {
        catalog.push(row(
            &format!("skill.demo.{skill}"),
            json!({"ability":"int"}),
        ));
    }
    (catalog, input)
}

fn option<'a>(result: &'a BuilderResult, group: &str, id: &str) -> &'a ChoiceOptionView {
    choice(result, group)
        .options
        .iter()
        .find(|row| row.id == id)
        .unwrap()
}

fn projected(result: &BuilderResult, group: &str, id: &str) -> Benefit {
    option(result, group, id).benefits[0].benefit.clone()
}

#[test]
fn conditional_training_reacts_to_ordinary_choices_and_projects_the_retained_benefit() {
    let (catalog, mut input) = skill_training_fixture();
    let initial = evaluate(&catalog, &input);
    let arcana = catalog[1].reference.clone();
    assert_eq!(
        projected(&initial, "conditional", "arcana"),
        Benefit::Proficiency {
            entry: arcana.clone()
        }
    );
    assert_eq!(
        projected(&initial, "conditional", "history"),
        Benefit::Expertise {
            entry: catalog[2].reference.clone()
        }
    );
    select(&mut input, &initial, "conditional", &["arcana"]);
    let learned = evaluate(&catalog, &input);
    assert_eq!(
        projected(&learned, "conditional", "arcana"),
        Benefit::Proficiency {
            entry: arcana.clone()
        }
    );
    assert!(option(&learned, "ordinary", "arcana").available);
    select(&mut input, &initial, "ordinary", &["arcana"]);
    let specialized = evaluate(&catalog, &input);
    assert_eq!(
        projected(&specialized, "conditional", "arcana"),
        Benefit::Expertise {
            entry: arcana.clone()
        }
    );
    assert!(specialized.grants.iter().any(|grant| {
        grant.source == catalog[0].reference
            && grant.level == 2
            && grant.benefit
                == (Benefit::Expertise {
                    entry: arcana.clone(),
                })
    }));
    assert_eq!(
        specialized
            .grants
            .iter()
            .filter(|grant| {
                grant.benefit
                    == (Benefit::Proficiency {
                        entry: arcana.clone(),
                    })
            })
            .count(),
        1
    );
    input.choices.remove(&choice(&initial, "ordinary").id);
    assert_eq!(
        evaluate(&catalog, &input).retained_choices,
        learned.retained_choices
    );
}

#[test]
fn advancement_uses_only_recorded_ranks_and_their_original_level() {
    let (catalog, mut input) = skill_training_fixture();
    let arcana = catalog[1].reference.clone();
    let history = catalog[2].reference.clone();
    input.transcribed_proficiencies = Some(TranscribedProficiencies {
        level: 1,
        ranks: [
            ("skill.arcana".into(), ProficiencyRank::Proficient),
            ("skill.history".into(), ProficiencyRank::None),
            ("skill.nature".into(), ProficiencyRank::Expertise),
        ]
        .into(),
    });
    let initial = evaluate_advancement(&catalog, &input, 1);
    assert_eq!(
        projected(&initial, "conditional", "arcana"),
        Benefit::Expertise {
            entry: arcana.clone()
        }
    );
    assert_eq!(
        projected(&initial, "conditional", "history"),
        Benefit::Proficiency {
            entry: history.clone()
        }
    );
    assert!(
        option(&initial, "conditional", "nature")
            .issues
            .iter()
            .any(|issue| issue.code == "duplicate_expertise")
    );
    assert!(
        option(&initial, "conditional", "religion")
            .issues
            .iter()
            .any(|issue| issue.code == "skill_rank_unverified")
    );
    assert!(!option(&initial, "ordinary", "arcana").available);
    select(&mut input, &initial, "conditional", &["history"]);
    let confirmed = evaluate_advancement(&catalog, &input, 1);
    assert!(confirmed.grants.iter().any(|grant| {
        grant.level == 2
            && grant.benefit
                == (Benefit::Proficiency {
                    entry: history.clone(),
                })
    }));
    assert!(
        confirmed
            .retained_choices
            .contains_key(&choice(&initial, "conditional").id)
    );

    // Replaying the confirmation at a higher level still uses the original snapshot.
    input.classes.push(catalog[0].reference.clone());
    let next = evaluate_advancement(&catalog, &input, 2);
    assert_eq!(
        projected(&next, "conditional", "history"),
        Benefit::Proficiency {
            entry: history.clone()
        }
    );
    assert!(option(&next, "expertise", &arcana.key()).available);
    assert!(option(&next, "expertise", &history.key()).available);
    assert!(!option(&next, "expertise", &catalog[3].reference.key()).available);

    // A snapshot taken after an already acquired option cannot change its historical benefit.
    let mut before_snapshot = input.clone();
    before_snapshot.transcribed_proficiencies = None;
    let historical = evaluate_advancement(&catalog, &before_snapshot, 2);
    input.transcribed_proficiencies.as_mut().unwrap().level = 2;
    let later_snapshot = evaluate_advancement(&catalog, &input, 2);
    assert_eq!(
        projected(&later_snapshot, "conditional", "history"),
        projected(&historical, "conditional", "history")
    );
    assert!(!option(&later_snapshot, "expertise", &history.key()).available);
}

#[test]
fn old_transcripts_keep_qualified_choices_and_cannot_accept_unverified_skill_ranks() {
    let (catalog, mut input) = skill_training_fixture();
    input.transcribed_proficiencies = Some(TranscribedProficiencies::default());
    let initial = evaluate_advancement(&catalog, &input, 1);
    assert!(option(&initial, "conditional", "history").available);
    assert!(!option(&initial, "conditional", "arcana").available);
    select(&mut input, &initial, "conditional", &["arcana"]);
    let blocked = evaluate_advancement(&catalog, &input, 1);
    assert!(
        !blocked
            .retained_choices
            .contains_key(&choice(&initial, "conditional").id)
    );
    assert!(
        blocked
            .issues
            .iter()
            .any(|issue| issue.code == "skill_rank_unverified")
    );
    assert!(
        serde_json::to_value(&input)
            .unwrap()
            .get("transcribedProficiencies")
            .is_none()
    );
    assert!(
        serde_json::from_value::<BuilderInput>(json!({
            "transcribedProficiencies":{"level":1,"ranks":{"skill.arcana":"proficient"}}
        }))
        .is_err()
    );
}

#[test]
fn lineage_can_repeat_a_fixed_language_without_allowing_a_duplicate_language_choice() {
    let common = "language.demo.common";
    let dialect = "language.demo.dialect";
    let clan = "lineage.demo.highland";
    let traveller = "species.demo.traveller";
    let species = row(
        traveller,
        json!({
            "grants":[proficiency(common)],
            "choices":[
                {"id":"lineage","min":1,"max":1,"options":[
                    {"id":"fixed","entry":{"target":clan},"grants":[{"kind":"entry","entry":{"target":clan}}]},
                    {"id":"explicit","entry":{"target":clan},"grants":[proficiency(common)]}
                ]},
                {"id":"languages","min":1,"max":1,"options":[
                    {"id":"common","entry":{"target":common}},
                    {"id":"dialect","entry":{"target":dialect}}
                ]}
            ]
        }),
    );
    let lineage = row(
        clan,
        json!({
            "parent":{"target":traveller},
            "grants":[proficiency(common),proficiency(dialect)],
            "choices":[{"id":"local-language","min":1,"max":1,"options":[
                {"id":"common","entry":{"target":common}},
                {"id":"additional","entry":{"target":"language.demo.additional"}}
            ]}]
        }),
    );
    let mut input = BuilderInput {
        species: Some(species.reference.clone()),
        ..Default::default()
    };
    let catalog = [
        species.clone(),
        lineage.clone(),
        row(common, json!({})),
        row(dialect, json!({})),
        row("language.demo.additional", json!({})),
    ];
    let initial = evaluate(&catalog, &input);
    let lineage_group = choice(&initial, "lineage");
    let option = |id| {
        lineage_group
            .options
            .iter()
            .find(|option| option.id == id)
            .unwrap()
    };
    assert!(option("fixed").available);
    assert!(!option("explicit").available);
    select(&mut input, &initial, "lineage", &["explicit"]);
    let rejected = evaluate(&catalog, &input);
    assert!(!rejected.retained_choices.contains_key(&lineage_group.id));

    select(&mut input, &initial, "lineage", &["fixed"]);
    select(&mut input, &initial, "languages", &["dialect"]);
    let selected = evaluate(&catalog, &input);
    assert_eq!(
        selected.retained_choices.get(&lineage_group.id),
        Some(&vec!["fixed".into()])
    );
    assert!(
        !selected
            .retained_choices
            .contains_key(&choice(&selected, "languages").id)
    );
    let granted_common = selected
        .stats
        .proficiencies
        .iter()
        .filter(|entry| entry.key == common)
        .collect::<Vec<_>>();
    assert_eq!(granted_common.len(), 1);
    assert!(granted_common[0].sources.contains(&species.reference));
    assert!(granted_common[0].sources.contains(&lineage.reference));

    select(&mut input, &selected, "local-language", &["common"]);
    let nested = evaluate(&catalog, &input);
    assert_eq!(
        nested.retained_choices.get(&lineage_group.id),
        Some(&vec!["fixed".into()])
    );
    assert!(
        !nested
            .retained_choices
            .contains_key(&choice(&nested, "local-language").id)
    );
}

#[test]
fn skill_or_tool_selection_resolves_one_exact_proficiency_from_the_active_catalog() {
    let source = row(
        "species.demo.marsh-guide",
        json!({"traits":[{"target":"trait.demo.field-training"}]}),
    );
    let provider = row(
        "trait.demo.field-training",
        json!({"choices":[{"id":"field-training","min":1,"max":1,
            "selection":{"kind":"skillOrToolProficiency"}}]}),
    );
    assert!(validate_data("trait", &provider.data, "").is_empty());
    let mut catalog = vec![source.clone(), provider.clone()];
    let mut cases = Vec::new();
    for (id, data, allowed) in [
        ("skill.demo.navigation", json!({"ability":"wis"}), true),
        (
            "equipment.demo.dyes",
            json!({"semanticTags":["grimoria:focus/artisan-tool"]}),
            true,
        ),
        (
            "equipment.demo.horn",
            json!({"semanticTags":["grimoria:focus/instrument"]}),
            true,
        ),
        (
            "equipment.demo.picks",
            json!({"semanticTags":["grimoria:focus/thieves-tools"]}),
            true,
        ),
        ("equipment.demo.kit", json!({"tags":["t"]}), true),
        (
            "equipment.demo.tiles",
            json!({"category":"gaming-set"}),
            true,
        ),
        (
            "equipment.studio.survey-kit",
            json!({"category":"tool"}),
            true,
        ),
        (
            "equipment.demo.artisan-tools",
            json!({"tags":["at"]}),
            false,
        ),
        (
            "equipment.demo.musical-instrument",
            json!({"tags":["ins"]}),
            false,
        ),
        ("equipment.demo.gaming-set", json!({"tags":["gs"]}), false),
        (
            "equipment.demo.wagon",
            json!({"tags":["vehicle","land"]}),
            false,
        ),
        ("equipment.demo.rope", json!({"tags":["g"]}), false),
        ("language.demo.marsh", json!({}), false),
        (
            "proficiency.demo.weapons",
            json!({"category":"simple"}),
            false,
        ),
        (
            "weapon.demo.blade",
            json!({"semanticTags":["grimoria:focus/artisan-tool"]}),
            false,
        ),
    ] {
        let mut candidate = row(id, data);
        if id.starts_with("equipment.studio.") {
            candidate.homebrew = true;
            candidate.reference.pack_id = "homebrew.studio".into();
        }
        cases.push((candidate.reference.clone(), allowed));
        catalog.push(candidate);
    }
    let mut earlier = catalog[2].clone();
    earlier.reference.pack_id = "demo.earlier".into();
    earlier.edition = "2014".into();
    cases.push((earlier.reference.clone(), true));
    catalog.push(earlier);

    let mut retired = catalog[3].clone();
    retired.reference.pack_version = "1.0.0".into();
    retired.selectable = false;
    cases.push((retired.reference.clone(), false));
    catalog.push(retired.clone());

    let mut input = BuilderInput {
        species: Some(source.reference),
        ..Default::default()
    };
    input
        .historical_references
        .insert(retired.reference.clone());
    let initial = evaluate(&catalog, &input);
    let group = choice(&initial, "field-training");
    assert_eq!(group.source, provider.reference);
    assert_eq!(
        group.step,
        grimoria_compendium::builder::ChoiceStep::Proficiencies
    );
    assert_eq!((group.min, group.max), (1, 1));
    for (target, allowed) in &cases {
        let option_id = target.key();
        let option = group.options.iter().find(|row| row.id == option_id);
        assert_eq!(option.is_some(), *allowed, "{option_id}");
        if let Some(option) = option {
            assert!(option.available, "{option_id}");
            assert_eq!(option.entry.as_ref(), Some(target));
            assert!(
                matches!(&option.benefits[0].benefit, Benefit::Proficiency {entry} if entry == target)
            );
        }
        select(&mut input, &initial, "field-training", &[&option_id]);
        let result = evaluate(&catalog, &input);
        let grants = result
            .grants
            .iter()
            .filter(|row| row.source == provider.reference)
            .collect::<Vec<_>>();
        assert_eq!(grants.len(), usize::from(*allowed), "{option_id}");
        if let Some(grant) = grants.first() {
            assert!(matches!(&grant.benefit, Benefit::Proficiency {entry} if entry == target));
            assert!(result.references.contains(target));
        } else {
            assert!(
                result
                    .issues
                    .iter()
                    .any(|issue| issue.code == "invalid_choice")
            );
        }
    }

    let two = [cases[0].0.key(), cases[1].0.key()];
    select(&mut input, &initial, "field-training", &[&two[0], &two[1]]);
    assert!(
        evaluate(&catalog, &input)
            .issues
            .iter()
            .any(|issue| issue.code == "too_many_choices")
    );

    select(
        &mut input,
        &initial,
        "field-training",
        &[&retired.reference.key()],
    );
    for baseline in [0, 1] {
        let replayed = evaluate_advancement(&catalog, &input, baseline);
        assert!(replayed.grants.iter().any(|grant| grant.source == provider.reference
            && matches!(&grant.benefit, Benefit::Proficiency {entry} if entry == &retired.reference)));
    }
    let equivalents = grimoria_compendium::builder::proficiency_equivalences(&catalog);
    assert_eq!(
        equivalents.get(&retired.reference),
        equivalents.get(&catalog[3].reference)
    );
    assert!(equivalents.contains_key(&retired.reference));
}

#[test]
fn skill_or_tool_selection_schema_requires_one_proficiency_choice() {
    let selector = json!({"id":"field-training","min":1,"max":1,
        "selection":{"kind":"skillOrToolProficiency"}});
    assert!(validate_data("trait", &json!({"choices":[selector]}), "").is_empty());
    for (key, wrong) in [
        ("min", json!(0)),
        ("max", json!(2)),
        ("equipment", json!(true)),
        ("step", json!("equipment")),
        ("options", json!([{"id":"extra"}])),
    ] {
        let mut invalid = selector.clone();
        invalid[key] = wrong;
        assert!(
            !validate_data("trait", &json!({"choices":[invalid]}), "").is_empty(),
            "{key}"
        );
    }
    assert!(validate_data("equipment", &json!({"category":"tool"}), "").is_empty());
}

#[test]
fn advancement_uses_the_proficiency_from_its_own_rest_snapshot() {
    let source = row(
        "species.demo.marsh-guide",
        json!({"traits":[{"target":"trait.demo.field-training"}]}),
    );
    let provider = row(
        "trait.demo.field-training",
        json!({"choices":[{"id":"field-training","min":1,"max":1,
            "selection":{"kind":"skillOrToolProficiency"}}]}),
    );
    let original = row("skill.demo.listen", json!({"ability":"wis"}));
    let replacement = row("skill.demo.survey", json!({"ability":"wis"}));
    let later = row("skill.demo.trace", json!({"ability":"wis"}));
    let class = row(
        "class.demo.scout",
        json!({"hitDie":"d8","levels":[{"level":1},{"level":2,"choices":[
            {"id":"expertise","min":1,"max":1,"selection":{"kind":"skillExpertise"}},
            {"id":"practice","min":1,"max":1,"options":[
                {"id":"listen","prerequisites":[{"kind":"entry","entry":{"target":"skill.demo.listen"}}]},
                {"id":"survey","prerequisites":[{"kind":"entry","entry":{"target":"skill.demo.survey"}}]}
            ]}
        ]},{"level":3}]}),
    );
    let catalog = vec![
        source.clone(),
        provider.clone(),
        original.clone(),
        replacement.clone(),
        later.clone(),
        class.clone(),
    ];
    let mut input = BuilderInput {
        species: Some(source.reference),
        classes: vec![class.reference.clone()],
        ..Default::default()
    };
    let draft = evaluate(&catalog, &input);
    let skill_choice = choice(&draft, "field-training").id.clone();
    select(
        &mut input,
        &draft,
        "field-training",
        &[&original.reference.key()],
    );
    input.classes.push(class.reference.clone());

    let without_swap = evaluate_advancement(&catalog, &input, 1);
    let available = |report: &BuilderResult, group: &str, target: &str| {
        choice(report, group)
            .options
            .iter()
            .any(|option| option.id == target && option.available)
    };
    assert!(available(
        &without_swap,
        "expertise",
        &original.reference.key()
    ));
    assert!(!available(
        &without_swap,
        "expertise",
        &replacement.reference.key()
    ));

    let snapshot = |selected: &CatalogEntry| grimoria_compendium::builder::AdvancementProficiency {
        source: provider.reference.clone(),
        choice_id: skill_choice.clone(),
        initial: original.reference.clone(),
        selected: selected.reference.clone(),
    };
    input
        .advancement_proficiencies
        .insert(2, vec![snapshot(&replacement)]);
    let with_swap = evaluate_advancement(&catalog, &input, 1);
    assert!(!available(
        &with_swap,
        "expertise",
        &original.reference.key()
    ));
    assert!(available(
        &with_swap,
        "expertise",
        &replacement.reference.key()
    ));
    assert!(!available(&with_swap, "practice", "listen"));
    assert!(available(&with_swap, "practice", "survey"));

    let mut independent = catalog.clone();
    independent.last_mut().unwrap().data["levels"][1]["grants"] =
        json!([proficiency("skill.demo.listen")]);
    let multisource = evaluate_advancement(&independent, &input, 1);
    assert!(available(
        &multisource,
        "expertise",
        &original.reference.key()
    ));
    assert!(available(
        &multisource,
        "expertise",
        &replacement.reference.key()
    ));

    select(
        &mut input,
        &with_swap,
        "expertise",
        &[&replacement.reference.key()],
    );
    select(&mut input, &with_swap, "practice", &["survey"]);
    let confirmed = evaluate_advancement(&catalog, &input, 1);
    assert!(confirmed.grants.iter().any(|grant| grant.source == class.reference
        && matches!(&grant.benefit, Benefit::Expertise {entry} if entry == &replacement.reference)));
    assert!(confirmed.grants.iter().any(|grant| grant.source == provider.reference
        && matches!(&grant.benefit, Benefit::Proficiency {entry} if entry == &original.reference)));
    assert_eq!(
        confirmed.retained_choices[&skill_choice],
        vec![original.reference.key()]
    );

    input.classes.push(class.reference.clone());
    input
        .advancement_proficiencies
        .insert(3, vec![snapshot(&later)]);
    let advanced = evaluate_advancement(&catalog, &input, 2);
    assert_eq!(
        advanced.retained_choices[&skill_choice],
        vec![original.reference.key()]
    );
    assert!(advanced.grants.iter().any(|grant|
        matches!(&grant.benefit, Benefit::Expertise {entry} if entry == &replacement.reference)));
    assert_eq!(
        advanced.retained_choices[&choice(&with_swap, "practice").id],
        vec!["survey"]
    );

    let encoded = serde_json::to_value(&input).unwrap();
    assert!(encoded.get("advancementProficiencies").is_none());
}
