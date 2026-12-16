use grimoria_compendium::{parse_pack, validate_relations};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/fixtures/resonance.json"
    ))
    .unwrap()
}

#[test]
fn imports_a_pack_defined_ability_and_shield() {
    let pack = parse_pack(&fixture()).unwrap();
    assert!(validate_relations(&pack, &BTreeMap::new()).is_empty());
}

#[test]
fn bonus_action_options_import_only_independent_options_on_features() {
    let pack: Value = serde_json::from_str(include_str!(
        "../../../contracts/rules/fixtures/bonus-action-options.json"
    ))
    .unwrap();
    assert!(parse_pack(&pack).is_ok());
    for data in [
        json!({"version":2,"actions":["dash"]}),
        json!({"version":1,"actions":[]}),
        json!({"version":1,"actions":["dash","dash"]}),
        json!({"version":1,"actions":["attack"]}),
        json!({"version":1,"actions":["dash"],"cost":1}),
    ] {
        let mut candidate = pack.clone();
        candidate["entries"][0]["data"]["bonusActionOptions"] = data;
        let issues = parse_pack(&candidate).unwrap_err();
        assert!(
            issues
                .iter()
                .any(|issue| issue.path.contains("bonusActionOptions")),
            "{issues:?}"
        );
    }
    let issues = grimoria_compendium::domain_schema::validate_data(
        "effect",
        &pack["entries"][0]["data"],
        "/data",
    );
    assert!(!issues.is_empty());
}

#[test]
fn weapon_allocation_import_requires_a_concrete_attuned_weapon_without_exported_addends() {
    let input: Value = serde_json::from_str(include_str!(
        "../../../contracts/rules/fixtures/balanced-weapon.json"
    ))
    .unwrap();
    let pack = parse_pack(&input).unwrap();
    assert!(validate_relations(&pack, &BTreeMap::new()).is_empty());
    for (field, value) in [
        ("base", Value::Null),
        ("attunement", json!(false)),
        ("weaponBonusAllocation", json!({"version":1,"total":4})),
        (
            "modifiers",
            json!([{"stat":"armorClass","operation":"add","value":1}]),
        ),
    ] {
        let mut candidate = input.clone();
        candidate["entries"][2]["data"][field] = value;
        assert!(
            parse_pack(&candidate)
                .unwrap_err()
                .iter()
                .any(|error| { error.code == "invalid_weapon_bonus_allocation" })
        );
    }
}

#[test]
fn variant_selection_accepts_only_the_supported_magic_item_model() {
    use grimoria_compendium::{domain_schema::validate_data, semantic::requires_concrete_variant};

    let model = json!({"variantSelection":{"version":1},"rarity":"rare"});
    assert!(validate_data("magic-item", &model, "/data").is_empty());
    assert!(requires_concrete_variant(&model));
    assert!(!validate_data("item", &model, "/data").is_empty());
    for data in [
        json!({"variantSelection":{"version":2}}),
        json!({"variantSelection":{"version":1,"autoSelect":true}}),
        json!({"variantSelection":{"version":1},"base":{"target":"weapon.testatelier.training-sword"}}),
        json!({"variantSelection":{"version":1},"modifiers":[{"stat":"attack","operation":"add","value":1}]}),
    ] {
        assert!(!validate_data("magic-item", &data, "/data").is_empty());
    }
}

#[test]
fn attack_redirection_requires_a_shield_and_the_supported_distance() {
    let mut input = fixture();
    input["entries"].as_array_mut().unwrap().push(json!({
        "id":"magic-item.testatelier.redirect-shield","kind":"magic-item","source":"testatelier",
        "revision":1,"visibility":"public",
        "translations":{"en":{"name":"Training shield","description":"Synthetic example."}},
        "data":{"base":{"target":"shield.testatelier.bronze"},"attackRedirection":{"version":1,"distanceFeet":5}},
        "relations":[]
    }));
    let pack = parse_pack(&input).unwrap();
    assert!(validate_relations(&pack, &BTreeMap::new()).is_empty());
    let data = &mut input["entries"].as_array_mut().unwrap().last_mut().unwrap()["data"];
    data["attackRedirection"]["distanceFeet"] = json!(10);
    assert!(
        parse_pack(&input)
            .unwrap_err()
            .iter()
            .any(|error| error.code == "invalid_attack_redirection")
    );
}

#[test]
fn rejects_unknown_operations_versions_and_categories() {
    for (pointer, value) in [
        ("/entries/0/data/rules/version", json!(2)),
        (
            "/entries/0/data/rules/contributions/0/value/op",
            json!("eval"),
        ),
        (
            "/entries/0/data/rules/requires/term/tag",
            json!("grimoria:equipment/unknown"),
        ),
        (
            "/entries/1/data/semanticTags/0",
            json!("demo.other:material/bronze"),
        ),
        (
            "/entries/1/data/semanticTags/0",
            json!("grimoria:armor/heavy"),
        ),
        (
            "/entries/2/data/semanticCategory",
            json!("grimoria:equipment/shield"),
        ),
    ] {
        let mut input = fixture();
        *input.pointer_mut(pointer).unwrap() = value;
        assert!(parse_pack(&input).is_err(), "{pointer}");
    }
}

#[test]
fn three_values_preserve_undecided_facts_and_arithmetic_checks_overflow() {
    use grimoria_compendium::{
        builder::Ability,
        rules::{Context, EvalError, Expr, Predicate, Truth},
    };
    struct Unobserved;
    impl Context for Unobserved {
        fn ability_modifier(&self, _: Ability) -> Option<i32> {
            None
        }
        fn equipped_tag(&self, _: &str) -> Truth {
            Truth::Unknown
        }
        fn incapacitated(&self) -> Truth {
            Truth::False
        }
    }
    let unknown = json!({"op":"equippedTag","tag":"grimoria:equipment/shield"});
    let no = json!({"op":"incapacitated"});
    let yes = json!({"op":"not","term":no});
    for (definition, expected) in [
        (json!({"op":"not","term":unknown}), Truth::Unknown),
        (json!({"op":"all","terms":[unknown,no]}), Truth::False),
        (json!({"op":"any","terms":[no,unknown]}), Truth::Unknown),
        (json!({"op":"any","terms":[unknown,yes]}), Truth::True),
    ] {
        assert_eq!(
            serde_json::from_value::<Predicate>(definition)
                .unwrap()
                .evaluate(&Unobserved),
            expected
        );
    }
    let overflow = json!({"op":"add","left":{"op":"constant","value":i32::MAX},"right":{"op":"constant","value":1}});
    assert_eq!(
        serde_json::from_value::<Expr>(overflow.clone())
            .unwrap()
            .evaluate(&Unobserved),
        Err(EvalError::Overflow)
    );
    let mut invalid = fixture();
    invalid["entries"][0]["data"]["rules"]["contributions"][0]["value"] = overflow;
    assert!(parse_pack(&invalid).is_err());
    let mut deep = no;
    for _ in 0..18 {
        deep = json!({"op":"not","term":deep});
    }
    invalid["entries"][0]["data"]["rules"]["requires"] = deep;
    assert!(
        parse_pack(&invalid)
            .unwrap_err()
            .iter()
            .any(|e| e.code == "rule_complexity")
    );
}

#[test]
fn hp_thresholds_require_effective_totals_and_compare_without_rounding() {
    use grimoria_compendium::{
        builder::Ability,
        hit_points::HitPoints,
        rules::{Context, Predicate, Truth},
    };

    struct Health(Option<HitPoints>);
    impl Context for Health {
        fn ability_modifier(&self, _: Ability) -> Option<i32> {
            None
        }
        fn equipped_tag(&self, _: &str) -> Truth {
            Truth::Unknown
        }
        fn incapacitated(&self) -> Truth {
            Truth::Unknown
        }
        fn hit_points(&self) -> Option<HitPoints> {
            self.0
        }
    }

    let strict: Predicate =
        serde_json::from_value(json!({"op":"hpThreshold","percent":50,"comparison":"below"}))
            .unwrap();
    let inclusive: Predicate =
        serde_json::from_value(json!({"op":"hpThreshold","percent":50,"comparison":"atOrBelow"}))
            .unwrap();
    for (points, below, at_or_below) in [
        (None, Truth::Unknown, Truth::Unknown),
        (Some((0, 0)), Truth::Unknown, Truth::Unknown),
        (Some((5, 10)), Truth::False, Truth::True),
        (Some((5, 11)), Truth::True, Truth::True),
        (Some((6, 11)), Truth::False, Truth::False),
        (Some((u32::MAX, u32::MAX)), Truth::False, Truth::False),
    ] {
        let context = Health(points.map(|(current, maximum)| HitPoints {
            current,
            maximum,
            temporary: 100,
        }));
        assert_eq!(strict.evaluate(&context), below);
        assert_eq!(inclusive.evaluate(&context), at_or_below);
    }
}

#[test]
fn imports_only_supported_item_contexts_and_unconditional_static_modifiers() {
    let mut input = fixture();
    let items = input["entries"].as_array_mut().unwrap();
    items.insert(
        0,
        json!({
            "id": "magic-item.testatelier.sigil",
            "kind": "magic-item",
            "source": "testatelier",
            "revision": 1,
            "visibility": "public",
            "translations": {"en":{"name":"Training sigil","description":"Synthetic example."}},
            "data": {
                "attunement": true,
                "rules": {
                    "version": 1,
                    "trigger": "itemPassive",
                    "requires": {"op":"all","terms":[
                        {"op":"itemState","state":"attuned"},
                        {"op":"attackWeaponTag","tag":"grimoria:weapon/bow"}
                    ]},
                    "contributions": [
                        {"stat":"weapon.damage","operation":"add","value":{"op":"constant","value":2}},
                        {"stat":"weapon.proficiency","operation":"grant"}
                    ]
                },
                "modifiers":[{"stat":"armorClass","operation":"add","value":1}]
            },
            "relations": []
        }),
    );
    assert!(parse_pack(&input).is_ok());
    for (pointer, value, code) in [
        (
            "/entries/0/data/rules/requires/terms/1/tag",
            json!("grimoria:equipment/unknown"),
            "unknown_tag",
        ),
        (
            "/entries/0/data/rules/requires/terms/1",
            json!({"op":"hpThreshold","percent":101,"comparison":"below"}),
            "invalid_rule",
        ),
        (
            "/entries/0/data/rules/durationRounds",
            json!(1),
            "invalid_rule",
        ),
        (
            "/entries/0/data/rules/contributions/0/stat",
            json!("armor.class"),
            "invalid_rule",
        ),
        (
            "/entries/0/data/modifiers/0/condition",
            json!({"kind":"level","minimum":2}),
            "unsupported_item_modifier_condition",
        ),
        (
            "/entries/0/data/rules/trigger",
            json!("activate"),
            "invalid_rule",
        ),
        (
            "/entries/1/data/rules/requires",
            json!({"op":"itemState","state":"equipped"}),
            "invalid_rule",
        ),
    ] {
        let mut candidate = input.clone();
        let (parent, field) = pointer.rsplit_once('/').unwrap();
        let parent = candidate.pointer_mut(parent).unwrap();
        if parent.is_array() {
            parent[field.parse::<usize>().unwrap()] = value;
        } else {
            parent[field] = value;
        }
        assert!(
            parse_pack(&candidate)
                .unwrap_err()
                .iter()
                .any(|error| error.code == code),
            "{pointer}"
        );
    }
    input["entries"][0]["data"]["rules"]["requires"] =
        json!({"op":"incomingAttackMode","mode":"ranged"});
    assert!(parse_pack(&input).is_err());
    input["entries"][0]["data"]["rules"]["contributions"] = json!([{
        "stat":"defense.armorClass","operation":"add","value":{"op":"constant","value":2}
    }]);
    assert!(parse_pack(&input).is_ok());
    input["entries"][0]["data"]["rules"]["requires"] = json!({"op":"itemState","state":"held"});
    assert!(parse_pack(&input).is_err());
    input["entries"][0]["data"]["base"] = json!({"target":"shield.testatelier.bronze"});
    let pack = parse_pack(&input).unwrap();
    assert!(validate_relations(&pack, &BTreeMap::new()).is_empty());
}

#[test]
fn shields_share_classification_and_keep_their_own_numeric_profiles() {
    use grimoria_compendium::semantic::{SHIELD, base_data, equipment_has_tag};
    let pack = parse_pack(&fixture()).unwrap();
    let bronze = json!({"kind":"shield","data":pack.entries[1].data});
    let magic =
        json!({"kind":"magic-item","baseKind":"shield","baseData":{"armorBonus":2},"data":{}});
    assert!(equipment_has_tag(&bronze, SHIELD) && equipment_has_tag(&magic, SHIELD));
    assert!(equipment_has_tag(&bronze, "demo.atelier:material/bronze"));
    assert!(!equipment_has_tag(&magic, "demo.atelier:material/bronze"));
    assert_eq!(base_data(&bronze)["armorBonus"], 3);
    assert_eq!(base_data(&magic)["armorBonus"], 2);
    assert!(!equipment_has_tag(&bronze, "grimoria:armor/heavy"));
}

#[test]
fn acquired_pack_class_grants_the_ability_and_its_recoverable_pool() {
    use grimoria_compendium::builder::{BuilderInput, CatalogEntry, EntryRef, evaluate};
    let pack = parse_pack(&fixture()).unwrap();
    let catalog: Vec<_> = pack
        .entries
        .iter()
        .map(|e| CatalogEntry {
            reference: EntryRef {
                entry_id: e.id.clone(),
                pack_id: pack.manifest.id.clone(),
                pack_version: pack.manifest.version.clone(),
                revision: e.revision,
            },
            kind: e.kind.clone(),
            edition: "system".into(),
            name: e.translations["en"].name.clone(),
            data: e.data.clone(),
            relations: e.relations.clone(),
            dependencies: BTreeMap::new(),
            homebrew: true,
            selectable: true,
            operational: Default::default(),
        })
        .collect();
    let class = catalog
        .iter()
        .find(|e| e.kind == "class")
        .unwrap()
        .reference
        .clone();
    let input = BuilderInput {
        classes: vec![class],
        ..BuilderInput::default()
    };
    let result = serde_json::to_value(evaluate(&catalog, &input)).unwrap();
    assert!(
        result["grants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["benefit"]["entry"]["entryId"] == "feature.testatelier.resonance")
    );
    let pool = result["stats"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["entry"]["entryId"] == "resource.testatelier.spark")
        .unwrap();
    assert_eq!(pool["maximum"], 2);
    assert_eq!(pool["recovery"], "long-rest");
}

#[test]
fn published_registry_and_import_grammar_agree() {
    let registry: Value =
        serde_json::from_str(include_str!("../../../contracts/rules/registry.v1.json")).unwrap();
    let schema: Value =
        serde_json::from_str(grimoria_compendium::domain_schema::DATA_SCHEMA).unwrap();
    let defs = &schema["$defs"];
    assert_eq!(
        registry["version"],
        defs["ruleDefinition"]["properties"]["version"]["const"]
    );
    assert_eq!(
        registry["primitives"]["trigger"],
        json!(["activate", "effectApplied", "itemPassive"])
    );
    for (name, kind) in [("predicate", "rulePredicate"), ("expression", "ruleExpr")] {
        let operations: std::collections::BTreeSet<_> = defs[kind]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .map(|branch| branch["properties"]["op"]["const"].as_str().unwrap())
            .collect();
        let declared = registry["primitives"][name]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap())
            .collect();
        assert_eq!(operations, declared);
    }
    assert_eq!(
        registry["limits"]["contributions"],
        defs["ruleDefinition"]["properties"]["contributions"]["maxItems"]
    );
}
