use grimoria_compendium::{parse_pack, validate_relations};

#[test]
fn a_d20_substitution_upgrade_increases_an_exact_pool() {
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../contracts/rules/fixtures/d20-substitution.json"
    ))
    .unwrap();
    let pack = parse_pack(&data).expect("importable d20 profiles");
    assert!(validate_relations(&pack, &std::collections::BTreeMap::new()).is_empty());

    let mut invalid_count = data.clone();
    invalid_count["entries"][1]["data"]["d20Substitution"]["count"] = serde_json::json!(2);
    let pack = parse_pack(&invalid_count).expect("count is valid within its own field");
    assert!(
        validate_relations(&pack, &std::collections::BTreeMap::new())
            .iter()
            .any(|error| error.code == "invalid_d20_substitution_upgrade")
    );

    let mut wrong_edition_shape = data;
    wrong_edition_shape["entries"][0]["data"]["d20Substitution"]["rollKinds"] =
        serde_json::json!(["custom"]);
    assert!(parse_pack(&wrong_edition_shape).is_err());
}
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn fixture(file: &str) -> Value {
    serde_json::from_str(file).unwrap()
}

const ALMANAC: &str = include_str!("../../../contracts/compendium/fixtures/multisource.json");
const SUPPLEMENT: &str = include_str!("../../../contracts/compendium/fixtures/supplement.json");
const VEHICLE: &str =
    include_str!("../../../contracts/compendium/domains/vehicle-scene.fixture.json");

#[test]
fn scene_quantity_dice_require_valid_source_ranges_and_exclude_fixed_quantities() {
    let data = |quantity_dice: Value| {
        json!({"encounterScenes":{"paper-yard":{"version":1,"branches":{"arrivals":{
            "kind":"introduceCreature","statBlock":{"target":"creature.paper-yard.guard"},
            "quantityDice":quantity_dice,
        }}}}})
    };
    let validate =
        |data: &Value| grimoria_compendium::domain_schema::validate_data("lore", data, "/data");
    for dice in [
        json!({"count":1,"sides":3}),
        json!({"count":2,"sides":6}),
        json!({"count":2,"sides":4,"bonus":-1}),
        json!({"count":1,"sides":100}),
    ] {
        assert!(validate(&data(dice)).is_empty());
    }

    for dice in [
        json!({"count":0,"sides":6}),
        json!({"count":1,"sides":1}),
        json!({"count":2,"sides":6,"bonus":-2}),
        json!({"count":10,"sides":10,"bonus":1}),
        json!({"count":65535,"sides":65535}),
        json!({"count":2,"sides":6,"total":8}),
    ] {
        assert!(!validate(&data(dice)).is_empty());
    }

    let mut both = data(json!({"count":1,"sides":6}));
    both["encounterScenes"]["paper-yard"]["branches"]["arrivals"]["quantity"] = json!(2);
    assert!(!validate(&both).is_empty());
}

#[test]
fn creature_scene_groups_have_stable_slot_edges_and_a_bounded_combined_maximum() {
    let data = json!({"encounterScenes":{"paper-yard":{"version":1,"branches":{"arrivals":{
        "kind":"introduceCreatures","slots":{
            "first-guard":{"statBlock":{"target":"creature.paper-yard.guard"},
                "quantityDice":{"count":2,"sides":6}},
            "second-guard":{"statBlock":{"target":"creature.paper-yard.companion"},"quantity":88},
        },
    }}}}});
    let validate =
        |data: &Value| grimoria_compendium::domain_schema::validate_data("lore", data, "/data");
    assert!(validate(&data).is_empty());
    assert_eq!(
        grimoria_compendium::domain_schema::references(&data),
        vec![
            (
                "/encounterScenes/paper-yard/branches/arrivals/slots/first-guard/statBlock/target"
                    .into(),
                "creature.paper-yard.guard".into()
            ),
            (
                "/encounterScenes/paper-yard/branches/arrivals/slots/second-guard/statBlock/target"
                    .into(),
                "creature.paper-yard.companion".into()
            ),
        ]
    );
    let mut overflow = data.clone();
    overflow["encounterScenes"]["paper-yard"]["branches"]["arrivals"]["slots"]["second-guard"]["quantity"] =
        json!(89);
    assert!(
        validate(&overflow)
            .iter()
            .any(|e| e.path.ends_with("/arrivals/slots"))
    );
    let mut bad_group = data;
    let slots = bad_group["encounterScenes"]["paper-yard"]["branches"]["arrivals"]["slots"]
        .as_object_mut()
        .unwrap();
    let member = slots.remove("second-guard").unwrap();
    assert!(!validate(&bad_group).is_empty());
    bad_group["encounterScenes"]["paper-yard"]["branches"]["arrivals"]["slots"]["Unstable/slot"] =
        member;
    assert!(!validate(&bad_group).is_empty());
}

#[test]
fn a_vehicle_scene_import_requires_the_exact_vehicle_and_weapon_damage_type() {
    let data = fixture(VEHICLE);
    let pack = parse_pack(&data).expect("importable vehicle and custodian");
    assert!(validate_relations(&pack, &BTreeMap::new()).is_empty());

    let mut broken = data.clone();
    broken["entries"][2]["data"]["encounterScenes"]["south-berth"]["branches"]["introduce"]["vehicle"]
        ["target"] = json!("creature.paper-tides.paper-ferry");
    assert!(parse_pack(&broken).is_err());

    let mut broken = data.clone();
    broken["entries"][2]["data"]["encounterScenes"]["south-berth"]["branches"]["introduce"]["vehicle"]
        ["target"] = json!("vehicle.paper-tides.missing-ferry");
    let absent = parse_pack(&broken).expect("a missing target still has the right shape");
    assert!(
        validate_relations(&absent, &BTreeMap::new())
            .iter()
            .any(|e| e.code == "unresolved_reference")
    );

    let mut broken = data.clone();
    broken["entries"][1]["data"]["siegeWeapons"]["deck-bolt"]["attack"]["longRangeFeet"] =
        json!(39);
    assert!(parse_pack(&broken).is_err());

    let mut broken = data;
    broken["entries"][1]["data"]["siegeWeapons"]["deck-bolt"]["attack"]["damage"][0]["type"]["target"] =
        json!("damage-type.paper-tides.damagetype-psychic");
    assert!(parse_pack(&broken).is_err());
}

#[test]
fn editions_keep_distinct_ids_and_errata_keep_the_original_id() {
    let original = parse_pack(&fixture(ALMANAC)).unwrap();
    let older = &original.entries[0];
    let newer = &original.entries[1];
    assert_eq!(older.translations["en"].name, newer.translations["en"].name);
    assert_ne!(older.id, newer.id);
    assert_ne!(older.source, newer.source);
    let mut errata = fixture(ALMANAC);
    errata["manifest"]["version"] = json!("1.0.1");
    errata["entries"][1]["revision"] = json!(2);
    errata["entries"][1]["translations"]["en"]["description"] = json!("An amended example.");
    let amended = parse_pack(&errata).unwrap();
    assert_eq!(amended.entries[1].id, newer.id);
    assert_eq!(amended.entries[1].revision, newer.revision + 1);
}

#[test]
fn feat_equivalence_uses_a_declared_dependency_and_rejects_a_different_kind() {
    let mut input = fixture(ALMANAC);
    input["manifest"]["dependencies"] = json!([{"id": "demo.reprint", "version": "1.1.0"}]);
    input["entries"] = json!([{
        "id": "feat.glass2014.guardian", "source": "glass2014", "kind": "feat", "revision": 1,
        "visibility": "public", "translations": {"en": {"name": "Guardian", "description": "A synthetic feat."}},
        "data": {}, "relations": [{"kind": "equivalentTo", "target": "feat.glass2024.keeper"}]
    }]);
    let pack = parse_pack(&input).expect("valid equivalence between feats");
    assert!(
        validate_relations(
            &pack,
            &BTreeMap::from([("feat.glass2024.keeper".into(), "feat".into())])
        )
        .is_empty()
    );
    assert!(
        validate_relations(&pack, &BTreeMap::new())
            .iter()
            .any(|error| error.code == "unresolved_reference")
    );

    input["entries"][0]["relations"][0]["target"] = json!("class.glass2024.keeper");
    assert!(
        parse_pack(&input)
            .unwrap_err()
            .iter()
            .any(|error| error.code == "wrong_target_kind")
    );
}

#[test]
fn reports_unknown_schema_at_manifest_version() {
    let mut input = fixture(ALMANAC);
    input["manifest"]["schemaVersion"] = json!(8);
    let errors = parse_pack(&input).unwrap_err();
    assert_eq!(errors[0].path, "/manifest/schemaVersion");
    assert_eq!(errors[0].code, "unsupported_schema_version");
    assert!(errors[0].message.contains('8'));
}

#[test]
fn supplement_can_extend_only_an_available_class_list() {
    let base = parse_pack(&fixture(ALMANAC)).unwrap();
    let spell = parse_pack(&fixture(SUPPLEMENT)).unwrap();
    let installed = base
        .entries
        .iter()
        .map(|e| (e.id.clone(), e.kind.clone()))
        .collect();
    assert!(validate_relations(&spell, &installed).is_empty());
    let errors = validate_relations(&spell, &BTreeMap::new());
    assert_eq!(errors[0].path, "/entries/0/relations/0/target");
    assert_eq!(errors[0].code, "unresolved_reference");
    let mut wrong = fixture(SUPPLEMENT);
    wrong["entries"][0]["relations"][0]["target"] = json!("feat.glass2024.prism-keeper");
    assert_eq!(parse_pack(&wrong).unwrap_err()[0].code, "wrong_target_kind");
}

#[test]
fn rejects_duplicate_ids_missing_source_and_invalid_pins() {
    let mut input = fixture(ALMANAC);
    input["entries"][0]["id"] = input["entries"][1]["id"].clone();
    input["entries"][0]["source"] = json!("unlisted");
    input["manifest"]["dependencies"] = json!([{"id":"demo.other","version":"^1.0"}]);
    let errors = parse_pack(&input).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.path == "/manifest/dependencies/0/version")
    );
    input["manifest"]["dependencies"] = json!([]);
    let errors = parse_pack(&input).unwrap_err();
    for code in ["duplicate_id", "unknown_source", "invalid_entry_id"] {
        assert!(errors.iter().any(|e| e.code == code), "{errors:?}");
    }
}

#[test]
fn public_schema_matches_runtime_categories_and_validates_the_fixtures_offline() {
    use grimoria_compendium::{ENVELOPE_SCHEMA, MANIFEST_SCHEMA, PACK_SCHEMA, domain_schema};

    let envelope = fixture(ENVELOPE_SCHEMA);
    let manifest = fixture(MANIFEST_SCHEMA);
    let domains = fixture(domain_schema::DATA_SCHEMA);
    let published = fixture(PACK_SCHEMA);
    let registry = [&manifest, &envelope, &domains]
        .into_iter()
        .fold(jsonschema::Registry::new(), |registry, resource| {
            registry
                .add(resource["$id"].as_str().unwrap(), resource)
                .unwrap()
        })
        .prepare()
        .unwrap();
    let validator = jsonschema::options()
        .with_registry(&registry)
        .build(&published)
        .unwrap();
    let expected = domain_schema::KINDS.to_vec();
    let envelope_kinds = envelope
        .pointer("/properties/entries/items/properties/kind/enum")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|kind| kind.as_str().unwrap())
        .collect::<Vec<_>>();
    let dispatch = published
        .pointer("/properties/entries/items/allOf")
        .unwrap()
        .as_array()
        .unwrap();
    let dispatched = dispatch
        .iter()
        .map(|rule| rule["if"]["properties"]["kind"]["const"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(expected, envelope_kinds);
    assert_eq!(expected, dispatched);
    for input in [fixture(ALMANAC), fixture(SUPPLEMENT), illustrated_entry()] {
        assert!(
            validator.is_valid(&input),
            "{:?}",
            validator.validate(&input).err()
        );
    }
    let mut broken = fixture(SUPPLEMENT);
    broken["entries"][0]["data"]["level"] = json!(17);
    assert!(!validator.is_valid(&broken));
    let diagnostics = parse_pack(&broken).unwrap_err();
    assert!(
        diagnostics
            .iter()
            .any(|e| e.path == "/entries/0/data/level")
    );
}

#[test]
fn dependency_resolution_checks_embedded_targets_at_their_field_path() {
    let mut input = fixture(ALMANAC);
    input["entries"][1]["data"]["levels"][0]["grants"] = json!([{
        "kind":"entry","entry":{"target":"feature.mirror.lens"}
    }]);
    let pack = parse_pack(&input).unwrap();
    let errors = validate_relations(&pack, &BTreeMap::new());
    assert_eq!(errors.len(), 1);
    assert_eq!(
        errors[0].path,
        "/entries/1/data/levels/0/grants/0/entry/target"
    );
    let available = BTreeMap::from([("feature.mirror.lens".to_owned(), "feature".to_owned())]);
    assert!(validate_relations(&pack, &available).is_empty());
}

#[test]
fn rejects_text_that_postgres_cannot_store_and_reports_escaped_pointers() {
    let mut input = fixture(ALMANAC);
    input["entries"][0]["translations"]["en"]["description"] = json!("Nul\0text");
    let error = parse_pack(&input).unwrap_err().remove(0);
    assert_eq!(error.path, "/entries/0/translations/en/description");
    assert_eq!(error.code, "invalid_text");
    let error =
        grimoria_compendium::check_text_encoding(&json!({"a/b~": {"Nul\0key": 12}})).unwrap_err();
    assert_eq!(error.path, "/a~1b~0");
}

#[test]
fn missing_required_fields_report_the_complete_pointer() {
    let mut input = fixture(ALMANAC);
    input["manifest"].as_object_mut().unwrap().remove("sources");
    let errors = parse_pack(&input).unwrap_err();
    assert!(errors.iter().any(|error| error.path == "/manifest/sources"));
}

#[test]
fn rejects_identifiers_too_long_for_composite_catalog_indexes() {
    let mut input = fixture(ALMANAC);
    input["entries"][0]["id"] = json!(format!("class.glass2014.{}", "a".repeat(256)));
    assert!(
        parse_pack(&input)
            .unwrap_err()
            .iter()
            .any(|e| e.path == "/entries/0/id")
    );
}

#[test]
fn distinguishes_variant_history_grants_prerequisites_and_citations() {
    let mut input = fixture(ALMANAC);
    let links = json!([
        {"kind":"revisionOf","target":"class.glass2014.prism-keeper"},
        {"kind":"variantOf","target":"class.glass2014.prism-keeper"},
        {"kind":"grants","target":"feature.mirror.lens"},
        {"kind":"prerequisite","target":"feat.mirror.study"},
        {"kind":"references","target":"lore.mirror.introduction"}
    ]);
    input["entries"][1]["relations"] = links;
    input["manifest"]["dependencies"] = json!([{"id":"demo.mirror","version":"1.0.0"}]);
    let pack = parse_pack(&input).unwrap();
    let dependencies = BTreeMap::from([
        ("feature.mirror.lens".to_owned(), "feature".to_owned()),
        ("feat.mirror.study".to_owned(), "feat".to_owned()),
        ("lore.mirror.introduction".to_owned(), "lore".to_owned()),
    ]);
    assert!(validate_relations(&pack, &dependencies).is_empty());
    for (index, wrong_kind) in ["feat", "spell", "setting", "adventure"].iter().enumerate() {
        input["entries"][1]["relations"][index]["target"] =
            json!(format!("{wrong_kind}.mirror.example"));
    }
    let errors = parse_pack(&input).unwrap_err();
    assert_eq!(errors.len(), 4);
    for (index, error) in errors.iter().enumerate() {
        assert_eq!(error.path, format!("/entries/1/relations/{index}/target"));
        assert_eq!(error.code, "wrong_target_kind");
    }
}

#[test]
fn a_homebrew_casting_exception_links_to_its_beast_form_feature() {
    let mut input = fixture(SUPPLEMENT);
    let form = "feature.mirror.reflected-beast";
    let exception = "feature.mirror.reflected-speech";
    let resource = "resource.mirror.reflected-forms";
    let class = "class.glass2024.prism-keeper";
    let entry = |id, kind, data| {
        json!({"id":id,"kind":kind,"source":"mirror","revision":1,"visibility":"public",
            "translations":{"en":{"name":"Mirror aptitude","description":"Synthetic feature.","aliases":[]}},
            "data":data,"relations":[]})
    };
    input["entries"] = json!([
        entry(
            form,
            "feature",
            json!({"transformation":{"version":1,"hitPoints":"levelTemporary",
            "retain":["classFeatures"],"creatureType":"beast","equipment":"chosen","blocksCasting":true,"activation":{
                "class":{"target":class},"resource":{"target":resource},"action":"bonusAction",
                "learning":"known","levels":[{"at":2,"maximumChallenge":0.25,"knownForms":1}]
            }}})
        ),
        entry(
            exception,
            "feature",
            json!({"castingException":{"version":1,"kind":"beastCasting2024","form":{"target":form}}})
        ),
        entry(
            resource,
            "resource",
            json!({"unit":"uses","maximum":2,"recovery":"long-rest"})
        ),
    ]);
    let installed = BTreeMap::from([(class.to_string(), "class".to_string())]);
    let pack = parse_pack(&input).unwrap();
    assert!(validate_relations(&pack, &installed).is_empty());
    input["entries"][1]["data"]["castingException"]["form"]["target"] =
        json!("feature.mirror.unavailable");
    let unresolved = parse_pack(&input).unwrap();
    assert!(
        validate_relations(&unresolved, &installed)
            .iter()
            .any(|error| error.path.ends_with("/castingException/form/target"))
    );
    input["entries"][1]["data"]["castingException"]["kind"] = json!("somaticWithOccupiedHands");
    assert!(parse_pack(&input).is_err());
}

fn illustrated_entry() -> Value {
    let mut pack = fixture(ALMANAC);
    pack["manifest"]["assets"] = json!([{
        "path": "assets/prism.png",
        "sha256": "82f8dfc75694b4c381726ce88c36ad493449c359fafb26a612464167ab3ae907"
    }]);
    pack["entries"][0]["illustrations"] = json!([{
        "path": "assets/prism.png",
        "alt": {
            "en": "Three etched prisms in a row, with the center prism turned clockwise.",
            "it": "Tre prismi incisi in fila, con quello centrale ruotato in senso orario."
        }
    }]);
    pack
}

#[test]
fn accepts_illustrated_entries_and_legacy_entries_without_illustrations() {
    let input = illustrated_entry();
    let pack = parse_pack(&input).unwrap();
    assert_eq!(serde_json::to_value(pack).unwrap(), input);
}

#[test]
fn illustrations_require_declared_images_and_localized_alt_text() {
    let mut input = illustrated_entry();
    input["entries"][0]["illustrations"][0]["alt"] = json!({"it":"Un prisma inclinato."});
    assert!(
        parse_pack(&input)
            .unwrap_err()
            .iter()
            .any(|e| e.path == "/entries/0/illustrations/0/alt/en")
    );
    input["entries"][0]["illustrations"][0]["alt"] = json!({"en":" "});
    assert!(
        parse_pack(&input)
            .unwrap_err()
            .iter()
            .any(|e| e.path == "/entries/0/illustrations/0/alt/en")
    );
    input["entries"][0]["illustrations"][0]["alt"] = json!({"en":"A prism","de":"Ein Prisma"});
    let second = input["entries"][0]["illustrations"][0].clone();
    input["entries"][0]["illustrations"]
        .as_array_mut()
        .unwrap()
        .push(second);
    input["manifest"]["assets"] = json!([]);
    let errors = parse_pack(&input).unwrap_err();
    for (field, code) in [
        ("0/path", "unknown_asset"),
        ("0/alt/de", "undeclared_language"),
        ("1/path", "duplicate_illustration"),
    ] {
        assert!(
            errors
                .iter()
                .any(|e| e.path == format!("/entries/0/illustrations/{field}") && e.code == code),
            "{errors:?}"
        );
    }
}

#[test]
fn only_safe_local_raster_illustration_paths_are_accepted() {
    for path in [
        "https://example.test/a.png",
        "assets/../else.png",
        "assets/image.svg",
        "assets/image.HTML",
        "assets/./img.png",
    ] {
        let mut input = illustrated_entry();
        input["manifest"]["assets"][0]["path"] = json!(path);
        input["entries"][0]["illustrations"][0]["path"] = json!(path);
        assert!(parse_pack(&input).is_err(), "{path}");
    }
}

#[test]
fn ritual_grants_validate_fixed_and_choice_targets_across_exact_dependencies() {
    use grimoria_compendium::validate_ritual_grants;
    use std::collections::BTreeSet;
    let mut pack = parse_pack(&fixture(ALMANAC)).unwrap();
    let local = "spell.demo.local-vigil";
    let external = "spell.demo.other-vigil";
    pack.entries[0].kind = "spell".into();
    pack.entries[0].id = local.into();
    pack.entries[0].data = json!({"ritual":true});
    pack.entries[1].data = json!({
        "choices":[{"id":"tradition","options":[{"entry":{"target":external}}]}],
        "spellGrants":[{"target":local,"ritualOnly":true},{"targetChoice":"tradition","ritualOnly":true}]});
    assert!(validate_ritual_grants(&pack, &BTreeSet::from([external])).is_empty());
    let errors = validate_ritual_grants(&pack, &BTreeSet::new());
    assert_eq!(errors.len(), 1);
    assert_eq!(
        errors[0].path,
        "/entries/1/data/choices/0/options/0/entry/target"
    );
    pack.entries[0].data["ritual"] = json!(false);
    assert_eq!(validate_ritual_grants(&pack, &BTreeSet::new()).len(), 2);
}

#[test]
fn feature_transformation_orders_thresholds_by_at_and_progressions_by_level() {
    use grimoria_compendium::domain_schema::validate_data;
    let profile = json!({
        "transformation":{
            "version":1,"hitPoints":"formWithOverflow","retain":[],
            "creatureType":"beast","equipment":"melded",
            "activation":{
                "class":{"target":"class.demo.walker"},
                "resource":{"target":"resource.demo.uses"},
                "action":"action","learning":"seen",
                "levels":[
                    {"at":2,"maximumChallenge":0.25,"prohibits":["fly","swim"]},
                    {"at":4,"maximumChallenge":0.5,"prohibits":["fly"]},
                    {"at":8,"maximumChallenge":1}
                ]
            }
        }
    });
    let progression = json!({
        "resource":{"target":"resource.demo.uses"},
        "levels":[{"level":2,"maximum":1},{"level":4,"maximum":2}]
    });
    assert!(validate_data("feature", &profile, "/data").is_empty());
    assert!(validate_data("progression", &progression, "/data").is_empty());
    for (first, next) in [(2, 2), (4, 3)] {
        let mut feature = profile.clone();
        feature["transformation"]["activation"]["levels"][0]["at"] = json!(first);
        feature["transformation"]["activation"]["levels"][1]["at"] = json!(next);
        let diagnostics = validate_data("feature", &feature, "/data");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(
            diagnostics[0].path,
            "/data/transformation/activation/levels/1/at"
        );
    }
    for level in [1, 2] {
        let mut resource = progression.clone();
        resource["levels"][1]["level"] = json!(level);
        let diagnostics = validate_data("progression", &resource, "/data");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].path, "/data/levels/1/level");
    }
}

#[test]
fn casting_prerequisites_accept_only_recognized_class_features() {
    use grimoria_compendium::domain_schema::validate_data;

    let rule = |feature| json!({"prerequisites":[{"kind":"castingFeature","feature":feature}]});
    for feature in ["spellcasting", "pactMagic"] {
        assert!(validate_data("feat", &rule(feature), "/data").is_empty());
    }
    assert!(!validate_data("feat", &rule("innate"), "/data").is_empty());
}

#[test]
fn spell_form_reselection_requires_matching_bodies_and_cast_scope() {
    use grimoria_compendium::domain_schema::validate_data;

    let mut definition = json!({
        "level":1,"castingTime":{"amount":1,"unit":"action"},
        "components":{"verbal":true,"somatic":true},
        "duration":{"kind":"timed","amount":1,"unit":"hour","endsOn":["elapsed"]},
        "concentration":true,"range":{"kind":"self"},
        "transformation":{
            "version":1,"hitPoints":"formWithOverflow","retain":[],"equipment":"chosen",
            "criteria":{"forbiddenTypes":["construct","undead"],"seen":true},
            "reselection":{"action":"action","targets":"caster","hitPoints":"capCurrent"}
        }
    });
    fn valid_spell(doc: &serde_json::Value) -> bool {
        validate_data("spell", doc, "/data").is_empty()
    }
    assert!(valid_spell(&definition));
    assert!(!validate_data("feature", &definition, "/data").is_empty());
    definition["transformation"]["hitPoints"] = json!("retainedTemporary");
    assert!(!valid_spell(&definition));
    definition["transformation"]["reselection"]["hitPoints"] = json!("unchanged");
    assert!(valid_spell(&definition));
    definition["transformation"]["criteria"]["forbiddenTypes"] = json!([]);
    assert!(!valid_spell(&definition));
    definition["transformation"]["creatureType"] = json!("beast");
    assert!(valid_spell(&definition));
    definition["range"] = json!({"kind":"distance","feet":30});
    assert!(!valid_spell(&definition));
    definition["transformation"]["reselection"]["targets"] = json!("affected");
    definition["transformation"]["targetSave"] = json!("willing");
    assert!(valid_spell(&definition));
}

#[test]
fn creature_to_object_requires_supported_source_and_explicit_eligibility() {
    use grimoria_compendium::domain_schema::validate_data;

    let profile = |excludes| {
        json!({"version":1,"excludesZeroHp":excludes,"excludesShapechangers":excludes,
            "targetSave":"willingOrFailedSave","hitPoints":"objectNoOverflow"})
    };
    let mut spell = json!({
        "level":1,"castingTime":{"amount":1,"unit":"action"},"components":{},
        "duration":{"kind":"timed","amount":1,"unit":"hour","endsOn":["elapsed","concentration-lost"]},
        "concentration":true,"range":{"kind":"distance","feet":30},
        "save":{"ability":"wis","success":"custom"},
        "transformation":{"version":1,"hitPoints":"formWithOverflow","retain":[],
            "equipment":"melded","concentrationCompletion":"untilDispelled"},
        "creatureToObject":profile(true)
    });
    let accepted = |data: &serde_json::Value| validate_data("spell", data, "/data").is_empty();
    assert!(accepted(&spell));
    spell["creatureToObject"] = profile(false);
    assert!(accepted(&spell));
    for field in [
        "version",
        "hitPoints",
        "targetSave",
        "excludesZeroHp",
        "excludesShapechangers",
    ] {
        let mut incomplete = spell.clone();
        incomplete["creatureToObject"]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert!(!accepted(&incomplete), "{field}");
    }
    for (field, invalid) in [
        ("version", json!(2)),
        ("hitPoints", json!("formWithOverflow")),
        ("targetSave", json!("none")),
    ] {
        let mut incompatible = spell.clone();
        incompatible["creatureToObject"][field] = invalid;
        assert!(!accepted(&incompatible), "{field}");
    }
    spell["duration"]["unit"] = json!("minute");
    let errors = validate_data("spell", &spell, "/data");
    assert!(
        errors
            .iter()
            .any(|error| error.path == "/data/creatureToObject")
    );
}
