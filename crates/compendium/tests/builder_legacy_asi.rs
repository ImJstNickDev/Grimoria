use grimoria_compendium::{
    builder::{
        AbilityAssignment, AbilityMethod, Benefit, BuilderInput, BuilderResult, CatalogEntry,
        ChoiceView, EntryRef, evaluate, evaluate_advancement, legacy_asi_printing_options,
    },
    domain_schema::validate_data,
    parse_pack,
};
use serde_json::{Value, json};

fn entry(id: &str, edition: &str, data: Value) -> CatalogEntry {
    CatalogEntry {
        reference: EntryRef {
            pack_id: "demo.advances".into(),
            pack_version: "1.0.0".into(),
            entry_id: id.into(),
            revision: 1,
        },
        kind: id.split('.').next().unwrap().into(),
        name: id.rsplit('.').next().unwrap().into(),
        edition: edition.into(),
        data,
        relations: Vec::new(),
        dependencies: Default::default(),
        homebrew: false,
        selectable: true,
        operational: Default::default(),
    }
}

fn legacy_level(level: u8) -> Value {
    json!({
        "level": level,
        "choices": [{"id": "ability-package", "step": "features", "min": 1, "max": 1,
            "options": [{"id": "increase", "choices": [{"id": "allocate", "min": 1, "max": 1, "abilityIncreaseCap": 20,
                "options": [{"id": "strength", "grants": [{"kind": "modifier", "modifier": {"stat": "ability.str", "operation": "add", "value": 2}}]}]
            }]}]
        }],
        "featChoices": [{"id": "optional-feat", "anyEligible": true, "alternativeTo": "ability-package", "requiresPolicy": "legacyAsiFeats"}]
    })
}

fn group<'a>(result: &'a BuilderResult, level: u8, suffix: &str) -> &'a ChoiceView {
    result
        .choices
        .iter()
        .find(|row| row.level == level && row.id.ends_with(suffix))
        .unwrap()
}

fn has_grant(result: &BuilderResult, reference: &EntryRef) -> bool {
    result
        .grants
        .iter()
        .any(|grant| matches!(&grant.benefit, Benefit::Entry { entry, .. } if entry == reference))
}

fn base_build(classes: Vec<EntryRef>) -> BuilderInput {
    BuilderInput {
        classes,
        abilities: Some(AbilityAssignment {
            method: AbilityMethod::PhysicalRolls,
            scores: ["str", "dex", "con", "int", "wis", "cha"]
                .into_iter()
                .map(|ability| (ability.into(), 17))
                .collect(),
        }),
        ..Default::default()
    }
}

#[test]
fn legacy_asi_and_feat_share_one_group_and_one_benefit() {
    let class = entry(
        "class.legacy.guard",
        "2014",
        json!({"hitDie": "d10", "levels": [{"level": 1}, legacy_level(2)]}),
    );
    let mut feat = entry("feat.legacy.artisan", "2014", json!({}));
    feat.homebrew = true;
    let barred = entry(
        "feat.legacy.veteran",
        "2014",
        json!({"prerequisites": [{"kind": "level", "minimum": 3}]}),
    );
    let modern = entry("feat.modern.artisan", "2024", json!({}));
    let catalog = [class.clone(), feat.clone(), barred.clone(), modern.clone()];
    let mut build = base_build(vec![class.reference; 2]);

    let disabled = evaluate(&catalog, &build);
    let parent = group(&disabled, 2, "/ability-package");
    assert_eq!((parent.min, parent.max, parent.options.len()), (1, 1, 1));
    let id = parent.id.clone();
    build.choices.insert(id.clone(), vec![feat.reference.key()]);
    assert!(!has_grant(&evaluate(&catalog, &build), &feat.reference));

    build.legacy_asi_feats = true;
    let enabled = evaluate(&catalog, &build);
    let folded = group(&enabled, 2, "/ability-package");
    assert_eq!((&folded.id, folded.min, folded.max), (&id, 1, 1));
    assert_eq!(
        enabled.choices.iter().filter(|row| row.level == 2).count(),
        1
    );
    assert!(
        folded
            .options
            .iter()
            .any(|row| row.entry.as_ref() == Some(&barred.reference) && !row.available)
    );
    assert!(
        folded
            .options
            .iter()
            .any(|row| row.entry.as_ref() == Some(&modern.reference) && row.available)
    );
    assert!(has_grant(&enabled, &feat.reference));
    assert_eq!(enabled.stats.values["ability.str"].value, 17.0);

    build.choices.insert(id.clone(), vec!["increase".into()]);
    let asi = evaluate(&catalog, &build);
    let allocation = group(&asi, 2, "/allocate").id.clone();
    build
        .choices
        .insert(allocation.clone(), vec!["strength".into()]);
    let increased = evaluate(&catalog, &build);
    assert!(!has_grant(&increased, &feat.reference));
    assert_eq!(increased.stats.values["ability.str"].value, 19.0);
    let mut capped_catalog = catalog.clone();
    capped_catalog[0].data["levels"][0]["modifiers"] = json!([
        {"stat": "ability.str", "operation": "add", "value": 2}
    ]);
    let capped = evaluate(&capped_catalog, &build);
    assert_eq!(capped.stats.values["ability.str"].value, 19.0);
    assert!(
        capped
            .issues
            .iter()
            .any(|issue| issue.code == "ability_increase_cap")
    );

    build
        .choices
        .insert(id.clone(), vec![feat.reference.key(), "increase".into()]);
    let duplicate = evaluate(&capped_catalog, &build);
    assert!(
        duplicate
            .issues
            .iter()
            .any(|issue| issue.path == id && issue.code == "too_many_choices")
    );
    assert!(has_grant(&duplicate, &feat.reference));
    assert!(!duplicate.retained_choices.contains_key(&allocation));
    assert_eq!(duplicate.stats.values["ability.str"].value, 19.0);
}

#[test]
fn printing_options_respect_historical_class_and_homebrew_equivalence() {
    let mut class = entry(
        "class.legacy.warden",
        "2014",
        json!({"hitDie":"d8","levels":[{"level":1},legacy_level(2)]}),
    );
    class.selectable = false;
    let mut local = entry("feat.local.warden", "system", json!({}));
    local.homebrew = true;
    let mut modern = entry("feat.modern.warden", "2024", json!({}));
    modern.relations.push(grimoria_compendium::Relation {
        kind: "equivalentTo".into(),
        target: local.reference.entry_id.clone(),
    });
    let build = base_build(vec![class.reference.clone()]);
    let proposed = [local.reference.clone(), modern.reference.clone()].into();
    let expected = [local.reference.clone()].into();
    let catalog = [class, local, modern];

    assert!(
        legacy_asi_printing_options(&catalog, &build, None, &Default::default(), &proposed)
            .is_empty()
    );
    assert_eq!(
        legacy_asi_printing_options(&catalog, &build, Some(1), &Default::default(), &proposed),
        expected
    );
    assert!(
        legacy_asi_printing_options(&catalog, &build, Some(2), &expected, &proposed).is_empty()
    );
    assert!(
        legacy_asi_printing_options(&catalog, &build, Some(1), &expected, &proposed).is_empty()
    );
}

#[test]
fn printing_options_follow_subclass_selection_and_its_reachable_levels() {
    let class = entry(
        "class.modern.warden",
        "2024",
        json!({"hitDie":"d8","levels":[{"level":1},{"level":2,"subclasses":[
            {"target":"subclass.legacy.shoal"},{"target":"subclass.legacy.foam"}
        ]},{"level":3}]}),
    );
    let older = |id| {
        let mut feat = entry(id, "2014", json!({}));
        feat.selectable = false;
        feat
    };
    let shoal_feat = older("feat.legacy.shoal-sense");
    let foam_feat = older("feat.legacy.foam-sense");
    let subclass = |id, feat: &CatalogEntry| {
        let level = |level| {
            let mut record = legacy_level(level);
            record["featChoices"][0] = json!({
                "id":"optional-feat","alternativeTo":"ability-package","requiresPolicy":"legacyAsiFeats",
                "entries":[{"target":feat.reference.entry_id}]
            });
            record
        };
        entry(
            id,
            "2014",
            json!({"parent":{"target":class.reference.entry_id},
            "levels":[level(1),level(3)]}),
        )
    };
    let shoal = subclass("subclass.legacy.shoal", &shoal_feat);
    let foam = subclass("subclass.legacy.foam", &foam_feat);
    let both = [shoal_feat.reference.clone(), foam_feat.reference.clone()].into();
    let selected = [shoal_feat.reference.clone()].into();
    let mut build = base_build(vec![class.reference.clone()]);
    let mut catalog = [class.clone(), shoal.clone(), foam, shoal_feat, foam_feat];

    assert_eq!(
        legacy_asi_printing_options(&catalog, &build, Some(1), &Default::default(), &both),
        both
    );
    build.classes.push(class.reference.clone());
    assert!(
        legacy_asi_printing_options(&catalog, &build, Some(2), &Default::default(), &both)
            .is_empty()
    );
    let evaluation = evaluate(&catalog, &build);
    let group_id = group(&evaluation, 2, "/subclass").id.clone();
    build.choices.insert(group_id, vec![shoal.reference.key()]);
    assert_eq!(
        legacy_asi_printing_options(&catalog, &build, None, &Default::default(), &both),
        selected
    );

    catalog[1].selectable = false;
    build.historical_references.insert(shoal.reference);
    assert_eq!(
        legacy_asi_printing_options(&catalog, &build, Some(2), &Default::default(), &both),
        selected
    );
}

#[test]
fn legacy_asi_prefers_authorized_reprints_and_limits_a_printing_override_to_its_group() {
    let level = |n| {
        let mut row = legacy_level(n);
        row["featChoices"][0]
            .as_object_mut()
            .unwrap()
            .remove("anyEligible");
        row["featChoices"][0]["categories"] = json!(["general"]);
        row
    };
    let class = entry(
        "class.legacy.warden",
        "2014",
        json!({
            "hitDie":"d8", "levels":[{"level":1}, level(2), level(3), {"level":4,
                "featChoices":[{"id":"ordinary","anyEligible":true}]}]
        }),
    );
    let mut earlier = entry("feat.classic.warden", "2014", json!({"category":"general"}));
    let mut newer = entry("feat.modern.keep", "2024", json!({"category":"general"}));
    newer.relations.push(grimoria_compendium::Relation {
        kind: "revisionOf".into(),
        target: earlier.reference.entry_id.clone(),
    });
    let mut independent = entry("feat.local.keep", "system", json!({"category":"general"}));
    independent.homebrew = true;
    independent.name.clone_from(&newer.name);
    let barred = entry("feat.local.other", "2014", json!({"category":"origin"}));
    let catalog = [
        class.clone(),
        earlier.clone(),
        newer.clone(),
        independent.clone(),
        barred.clone(),
    ];
    let mut build = base_build(vec![class.reference.clone(); 4]);
    build.legacy_asi_feats = true;
    let first = evaluate(&catalog, &build);
    let options = group(&first, 2, "/ability-package");
    let id = options.id.clone();
    let states = |view: &ChoiceView, target: &EntryRef| {
        view.options
            .iter()
            .find(|row| row.entry.as_ref() == Some(target))
            .map(|row| row.available)
    };
    assert_eq!(states(options, &earlier.reference), None);
    assert_eq!(states(options, &newer.reference), Some(true));
    assert_eq!(states(options, &independent.reference), Some(true));
    assert_eq!(states(options, &barred.reference), None);

    earlier.selectable = false;
    let catalog = [
        class,
        earlier.clone(),
        newer.clone(),
        independent,
        barred.clone(),
    ];
    build
        .legacy_feat_printing_overrides
        .insert(earlier.reference.clone());
    build
        .legacy_feat_printing_overrides
        .insert(barred.reference.clone());
    let permitted = evaluate(&catalog, &build);
    let optional = group(&permitted, 2, "/ability-package");
    assert_eq!(states(optional, &earlier.reference), Some(true));
    assert_eq!(states(optional, &barred.reference), None);
    assert_ne!(
        states(group(&permitted, 4, "/feat-ordinary"), &earlier.reference),
        Some(true)
    );
    build.choices.insert(id, vec![earlier.reference.key()]);
    let acquired = evaluate(&catalog, &build);
    assert!(has_grant(&acquired, &earlier.reference));
    assert!(!has_grant(&acquired, &newer.reference));
    assert_eq!(
        states(group(&acquired, 3, "/ability-package"), &newer.reference),
        Some(false)
    );

    build
        .confirmed_legacy_asi_choices
        .clone_from(&build.choices);
    build
        .historical_references
        .insert(earlier.reference.clone());
    build.legacy_feat_printing_overrides.clear();
    let historical = evaluate_advancement(&catalog, &build, 2);
    assert!(has_grant(&historical, &earlier.reference));
    assert_eq!(
        states(
            group(&historical, 3, "/ability-package"),
            &earlier.reference
        ),
        None
    );
    assert!(
        serde_json::from_value::<BuilderInput>(
            json!({"legacyFeatPrintingOverrides":[earlier.reference]})
        )
        .is_err()
    );
}

#[test]
fn advancement_accepts_only_the_confirmed_old_option_after_policy_changes() {
    let legacy = entry(
        "class.legacy.guard",
        "2014",
        json!({"hitDie": "d10", "levels": [{"level": 1}, legacy_level(2)]}),
    );
    let second = entry(
        "class.legacy.scout",
        "2014",
        json!({"hitDie": "d8", "levels": [{"level": 1}, legacy_level(2)]}),
    );
    let feat = entry("feat.legacy.artisan", "2014", json!({}));
    let modern = entry("feat.modern.artisan", "2024", json!({}));
    let catalog = [legacy.clone(), second.clone(), feat.clone(), modern];
    let mut build = base_build(vec![
        legacy.reference.clone(),
        legacy.reference,
        second.reference.clone(),
        second.reference,
    ]);
    let initial = evaluate(&catalog, &build);
    let previous = group(&initial, 2, "/ability-package").id.clone();
    let fresh = group(&initial, 4, "/ability-package").id.clone();
    build
        .choices
        .insert(previous.clone(), vec![feat.reference.key()]);
    build.legacy_asi_feats = true;
    let forged = evaluate_advancement(&catalog, &build, 3);
    assert!(!has_grant(&forged, &feat.reference));
    assert!(!forged.retained_choices.contains_key(&previous));
    assert!(
        group(&forged, 4, "/ability-package")
            .options
            .iter()
            .any(|option| option.entry.as_ref() == Some(&feat.reference) && option.available)
    );

    build
        .confirmed_legacy_asi_choices
        .clone_from(&build.choices);
    build.legacy_asi_feats = false;
    let kept = evaluate_advancement(&catalog, &build, 3);
    assert!(has_grant(&kept, &feat.reference));
    assert_eq!(kept.retained_choices, build.choices);
    let next = group(&kept, 4, "/ability-package");
    assert_eq!((&next.id, next.options.len()), (&fresh, 1));
}

#[test]
fn native_feat_choices_are_independent_and_clients_cannot_set_legacy_policy() {
    let class = entry(
        "class.modern.guard",
        "2024",
        json!({"hitDie": "d10", "levels": [
            {"level": 1}, {"level": 2, "featChoices": [{"id": "improvement", "anyEligible": true}]}
        ]}),
    );
    let feat = entry("feat.modern.artisan", "2024", json!({}));
    let catalog = [class.clone(), feat];
    let mut build = base_build(vec![class.reference; 2]);
    let disabled = evaluate(&catalog, &build);
    build.legacy_asi_feats = true;
    assert_eq!(
        json!(evaluate(&catalog, &build).choices),
        json!(disabled.choices)
    );
    let encoded = serde_json::to_value(&build).unwrap();
    assert!(encoded.get("legacyAsiFeats").is_none());
    assert!(encoded.get("confirmedLegacyAsiChoices").is_none());
    assert!(serde_json::from_value::<BuilderInput>(json!({"legacyAsiFeats": true})).is_err());
    assert!(
        serde_json::from_value::<BuilderInput>(
            json!({"confirmedLegacyAsiChoices": {"old": ["new"]}})
        )
        .is_err()
    );
}

#[test]
fn alternative_declaration_requires_a_local_single_selection() {
    let valid = json!({"hitDie": "d10", "levels": [{"level": 1}, legacy_level(2)]});
    assert!(validate_data("class", &valid, "/data").is_empty());
    let mut broken = valid.clone();
    broken["levels"][1]["featChoices"][0]["alternativeTo"] = json!("missing");
    assert!(
        validate_data("class", &broken, "/data")
            .iter()
            .any(|error| error.path == "/data/levels/1/featChoices/0/alternativeTo")
    );
    broken = valid.clone();
    broken["levels"][1]["choices"][0]["min"] = json!(0);
    assert!(
        validate_data("class", &broken, "/data")
            .iter()
            .any(|error| error.code == "domain_value")
    );
    broken = valid.clone();
    broken["levels"][1]["featChoices"][0]["count"] = json!(2);
    assert!(
        validate_data("class", &broken, "/data")
            .iter()
            .any(|error| error.code == "domain_schema")
    );
    broken = valid;
    broken["levels"][1]["featChoices"][0]
        .as_object_mut()
        .unwrap()
        .remove("requiresPolicy");
    assert!(
        validate_data("class", &broken, "/data")
            .iter()
            .any(|error| error.code == "domain_schema")
    );
}

#[test]
fn mixed_source_pack_checks_legacy_alternatives_against_each_entrys_edition() {
    let legacy = json!({
        "manifest": {"schemaVersion": 1, "id": "demo.advances", "name": "Advances", "version": "1.0.0",
            "sources": [
                {"id": "pocket", "name": "Modern Cover", "edition": "2014", "family": "advances"},
                {"id": "classic", "name": "Classic Cover", "edition": "2024", "family": "advances"}
            ], "languages": ["en"], "dependencies": []
        },
        "entries": [
            {"id": "class.pocket.guard", "source": "pocket", "kind": "class", "revision": 1, "visibility": "public",
                "translations": {"en": {"name": "Guard", "description": "A synthetic class."}},
                "data": {"hitDie": "d10", "levels": [legacy_level(4)]}, "relations": []},
            {"id": "subclass.pocket.vanguard", "source": "pocket", "kind": "subclass", "revision": 1, "visibility": "public",
                "translations": {"en": {"name": "Vanguard", "description": "A synthetic subclass."}},
                "data": {"parent": {"target": "class.pocket.guard"}, "levels": [legacy_level(6)]}, "relations": []}
        ]
    });
    assert!(parse_pack(&legacy).is_ok());

    for (index, id) in ["class.classic.guard", "subclass.classic.vanguard"]
        .into_iter()
        .enumerate()
    {
        let mut modern = legacy.clone();
        modern["entries"][index]["id"] = json!(id);
        modern["entries"][index]["source"] = json!("classic");
        if index == 0 {
            modern["entries"][1]["data"]["parent"]["target"] = json!(id);
        }
        let errors = parse_pack(&modern).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].code, "invalid_legacy_feat_edition");
        assert_eq!(
            errors[0].path,
            format!("/entries/{index}/data/levels/0/featChoices/0/requiresPolicy")
        );
        assert!(errors[0].message.contains("2014"));

        modern["entries"][index]["data"]["levels"][0]["featChoices"] =
            json!([{"id": "improvement", "anyEligible": true}]);
        assert!(parse_pack(&modern).is_ok());
    }
}
