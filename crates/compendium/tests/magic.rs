use grimoria_compendium::domain_schema::validate_data;
use serde_json::json;

#[test]
fn antimagic_exemption_is_a_spell_area_declaration() {
    let spell = |exemption| {
        json!({"level":9,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"distance","feet":60},"components":{"verbal":true},
        "duration":{"kind":"timed","amount":10,"unit":"minute","endsOn":["elapsed"]},"concentration":false,
        "antimagicAreaImmune":exemption})
    };
    let issues = validate_data("spell", &spell(json!(true)), "/data");
    assert!(issues.is_empty(), "{issues:?}");
    for exemption in [
        json!(false),
        json!("ordinarySpell"),
        json!({"ongoing":true}),
    ] {
        assert!(
            validate_data("spell", &spell(exemption), "/data")
                .iter()
                .any(|issue| issue.path == "/data/antimagicAreaImmune")
        );
    }
}

#[test]
fn simultaneous_damage_profiles_fix_components_and_upcast_choices_at_import() {
    let spell = json!({"level":5,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"distance","feet":60},"components":{"verbal":true},
        "duration":{"kind":"instantaneous"},"concentration":false,
        "castDamageProfile":{"version":1,"components":[
            {"types":["fire"],"steps":[{"at":5,"count":4,"sides":6}]},
            {"types":["radiant"],"steps":[{"at":5,"count":4,"sides":6}]}
        ],"upcastChoice":{"components":[0,1],"countPerLevel":1}}});
    let errors = validate_data("spell", &spell, "/data");
    assert!(errors.is_empty(), "{errors:?}");
    for (pointer, invalid) in [
        ("/castDamageProfile/components/0/steps/0/at", json!(6)),
        ("/castDamageProfile/components/1/steps/0/count", json!(0)),
    ] {
        let mut malformed = spell.clone();
        *malformed.pointer_mut(pointer).unwrap() = invalid;
        assert!(
            !validate_data("spell", &malformed, "/data").is_empty(),
            "{pointer}"
        );
    }
    let mut invalid = spell.clone();
    invalid["castDamageProfile"]["upcastChoice"]["components"][1] = json!(2);
    assert!(!validate_data("spell", &invalid, "/data").is_empty());
    let mut invalid = spell;
    invalid["castDamageProfile"]["components"][1]["steps"][0]["bonus"] = json!(-4);
    assert!(!validate_data("spell", &invalid, "/data").is_empty());
}

#[test]
fn exhaustion_immunities_are_acquired_and_scoped_to_qualified_causes() {
    let data = |causes| json!({"exhaustionCauseImmunity":{"version":1,"causes":causes}});
    for kind in ["feature", "feat", "option", "trait"] {
        assert!(
            validate_data(
                kind,
                &data(json!(["dehydration", "malnutrition", "suffocation"])),
                "/data"
            )
            .is_empty(),
            "{kind}"
        );
    }
    for causes in [
        json!([]),
        json!(["ordinary"]),
        json!(["suffocation", "suffocation"]),
    ] {
        assert!(!validate_data("trait", &data(causes), "/data").is_empty());
    }
    assert!(!validate_data("condition", &data(json!(["suffocation"])), "/data").is_empty());
}

#[test]
fn physical_dice_can_target_ability_checks_and_concentration_separately() {
    let data = |scopes| {
        json!({"level":5,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"distance","feet":120},"components":{"verbal":true},
        "duration":{"kind":"instantaneous"},"concentration":false,
        "effectLifecycle":{"version":1,"physicalRollBonus":{"scopes":scopes,"count":1,"sides":6,"sign":"subtract"},
            "endOnSave":{"ability":"int","when":"endOfTargetTurn"}}})
    };
    assert!(
        validate_data(
            "spell",
            &data(json!(["attack", "abilityCheck", "concentration"])),
            "/data"
        )
        .is_empty()
    );
    assert!(
        validate_data(
            "spell",
            &data(json!(["attack", "save", "abilityCheck", "concentration"])),
            "/data"
        )
        .is_empty()
    );
    for scopes in [
        json!(["concentration", "concentration"]),
        json!(["concentrationCheck"]),
    ] {
        assert!(!validate_data("spell", &data(scopes), "/data").is_empty());
    }
}

#[test]
fn spell_grant_cost_and_class_limits_are_checked_at_import() {
    let grant = json!({"version":1,"target":"spell.phb-2014.fixture-lift","minLevel":3,"edition":"2014","ability":"wis",
        "castWithSlots":false,"freeComponents":"without-material","freeConcentration":"normal","targetScope":"self",
        "resource":{"target":"resource.phb-2014.fixture-points","amount":2},"class":{"target":"class.phb-2014.fixture-monk"},
        "scaling":{"costPerLevel":1,"limits":[{"classLevel":5,"maximumCost":3},{"classLevel":9,"maximumCost":4}]}});
    let validate = |grant| validate_data("option", &json!({"spellGrants":[grant]}), "/data");
    assert!(validate(grant.clone()).is_empty());
    let references =
        grimoria_compendium::domain_schema::references(&json!({"spellGrants":[grant]}));
    assert!(references.contains(&(
        "/spellGrants/0/class/target".into(),
        "class.phb-2014.fixture-monk".into(),
    )));
    for (pointer, value) in [
        ("/resource/amount", json!(0)),
        ("/resource/amount", json!(2.5)),
        ("/scaling/costPerLevel", json!(0)),
        ("/scaling/limits/1/classLevel", json!(4)),
        ("/scaling/limits/1/maximumCost", json!(2)),
        ("/class/target", json!("option.phb-2014.fixture-monk")),
        ("/targetScope", json!("others")),
    ] {
        let mut malformed = grant.clone();
        *malformed.pointer_mut(pointer).unwrap() = value;
        assert!(!validate(malformed).is_empty(), "{pointer}");
    }
    for field in ["class", "resource"] {
        let mut incomplete = grant.clone();
        incomplete.as_object_mut().unwrap().remove(field);
        assert!(!validate(incomplete).is_empty(), "{field}");
    }
}

#[test]
fn attunement_accepts_a_typed_casting_or_class_gate_alongside_a_description() {
    let mut item = json!({"attunement":true,"attunementRequirement":"Requisito sintetico",
        "attunementGate":{"version":1,"kind":"class","classIds":["class.phb-2014.wizard","class.phb-2024.wizard"]}});
    assert!(validate_data("magic-item", &item, "/data").is_empty());
    item["attunementGate"] = json!({"version":1,"kind":"class","classIds":["wizard"]});
    assert!(!validate_data("magic-item", &item, "/data").is_empty());
    item["attunementGate"] = json!({"version":1,"kind":"spellcaster"});
    assert!(validate_data("magic-item", &item, "/data").is_empty());
    item["attunementGate"]["version"] = json!(2);
    assert!(!validate_data("magic-item", &item, "/data").is_empty());
}

#[test]
fn an_importable_spell_can_declare_a_revision_specific_physical_roll() {
    let mut spell = json!({"level":1,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"touch"},
        "components":{"verbal":true},"duration":{"kind":"instantaneous"},"concentration":false,
        "castFormula":{"version":1,"kind":"healing","scale":"castLevel","addCastingModifier":true,
        "steps":[{"at":1,"count":2,"sides":8},{"at":2,"count":4,"sides":8}]}});
    let valid = validate_data("spell", &spell, "/data");
    assert!(valid.is_empty(), "{valid:?}");
    spell["castFormula"]["steps"][1]["at"] = json!(1);
    assert!(!validate_data("spell", &spell, "/data").is_empty());
}

#[test]
fn same_turn_limits_distinguish_slot_expenditure_from_a_bonus_action_cast() {
    use grimoria_compendium::magic::{Edition, TurnCast};
    let regular = TurnCast {
        slot: true,
        bonus_action: false,
        action_cantrip: false,
        leveled: true,
        quickened_revised: false,
    };
    let bonus = TurnCast {
        slot: false,
        bonus_action: true,
        action_cantrip: false,
        leveled: true,
        quickened_revised: false,
    };
    let cantrip = TurnCast {
        slot: false,
        bonus_action: false,
        action_cantrip: true,
        leveled: false,
        quickened_revised: false,
    };
    assert!(!bonus.permitted(Edition::Classic, &[regular]));
    assert!(!regular.permitted(Edition::Classic, &[bonus]));
    assert!(cantrip.permitted(Edition::Classic, &[bonus]));
    assert!(regular.permitted(Edition::Classic, &[regular]));
    assert!(bonus.permitted(Edition::Revised, &[regular]));
    assert!(!regular.permitted(Edition::Revised, &[regular]));
}

#[test]
fn scaling_uses_the_declared_axis_and_missing_modifiers_remain_unknown() {
    use grimoria_compendium::magic::Formula;
    let spell: Formula = serde_json::from_value(json!({"version":1,"kind":"damage",
        "scale":"characterLevel","steps":[{"at":1,"count":1,"sides":6},
        {"at":5,"count":2,"sides":6}],"addCastingModifier":true}))
    .unwrap();
    spell.validate(0).unwrap();
    assert_eq!(spell.resolve(0, 5, Some(3)).unwrap().count, 2);
    assert_eq!(spell.resolve(0, 4, Some(-2)).unwrap().bonus, -2);
    assert!(spell.resolve(0, 5, None).is_none());
}

#[test]
fn upcast_duration_thresholds_replace_concentration_only_at_the_declared_level() {
    use grimoria_compendium::magic::duration_at;
    let mut spell = json!({"level":2,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"touch"},
        "components":{"verbal":true},"duration":{"kind":"timed","amount":1,"unit":"minute","endsOn":["elapsed","concentration-lost"]},"concentration":true,
        "castDurationSteps":[{"at":4,"duration":{"kind":"timed","amount":8,"unit":"hour","endsOn":["elapsed"]},"concentration":false}]});
    assert!(validate_data("spell", &spell, "/data").is_empty());
    assert_eq!(duration_at(&spell, 3), (&spell["duration"], true));
    assert_eq!(
        duration_at(&spell, 5),
        (&spell["castDurationSteps"][0]["duration"], false)
    );
    spell["castDurationSteps"][0]["at"] = json!(1);
    assert!(!validate_data("spell", &spell, "/data").is_empty());
}

#[test]
fn metamagic_eligibility_respects_scope_revisions_and_physical_dice() {
    use grimoria_compendium::magic::{Alteration as A, Edition as E, SpellTraits};
    let spell = json!({"range":{"kind":"distance","feet":30},"save":{"ability":"dex","success":"half"},
        "castTargetLimit":{"kind":"recipients","scale":"castLevel","steps":[{"at":1,"maximum":1},{"at":2,"maximum":2}]},
        "castTraits":{"version":1,"singleCreature":true,"damageTypes":["fire","force"]}});
    let single = SpellTraits::read(&spell, 1, 1, Some(3));
    assert!(single.permits(A::Twinned, E::Classic));
    assert!(single.permits(A::Twinned, E::Revised));
    assert!(single.permits(A::Transmuted, E::Revised));
    assert!(single.permits(A::Careful, E::Revised));
    assert!(!single.permits(A::Seeking, E::Revised));
    let multiple = SpellTraits::read(&spell, 2, 1, Some(3));
    assert!(!multiple.permits(A::Twinned, E::Classic));
    assert!(
        !SpellTraits::read(
            &json!({"castTraits":{"version":1,"damageTypes":["force"]}}),
            1,
            1,
            None
        )
        .permits(A::Transmuted, E::Classic)
    );
}

#[test]
fn registered_domain_adapters_point_to_existing_pack_contracts() {
    let registry: serde_json::Value =
        serde_json::from_str(include_str!("../../../contracts/rules/registry.v1.json")).unwrap();
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../../../contracts/compendium/domains/data.schema.json"
    ))
    .unwrap();
    for (name, adapter) in registry["domainAdapters"].as_object().unwrap() {
        if let Some(path) = adapter["schema"].as_str() {
            let fragment = path
                .strip_prefix("../compendium/domains/data.schema.json#")
                .expect(name);
            assert!(
                schema.pointer(fragment).is_some(),
                "{name} references an absent contract"
            );
        }
    }
}

#[test]
fn an_acquired_grant_can_bind_one_local_choice_of_casting_ability() {
    let mut feat = json!({"abilityOptions":[{"abilities":["int","wis","cha"],"choose":1,"increase":1}],
        "spellGrants":[{"version":1,"target":"spell.prism-ray","minLevel":1,"edition":"2014",
            "abilityChoice":"ability-increase-1","castWithSlots":true,"freeComponents":"normal","freeConcentration":"normal"}]});
    let valid = validate_data("feat", &feat, "/data");
    assert!(valid.is_empty(), "{valid:?}");
    feat["spellGrants"][0]["abilityChoice"] = json!("missing");
    assert!(!validate_data("feat", &feat, "/data").is_empty());
    feat["spellGrants"][0]["abilityChoice"] = json!("ability-increase-1");
    feat["abilityOptions"][0]["choose"] = json!(2);
    assert!(!validate_data("feat", &feat, "/data").is_empty());
}

#[test]
fn a_spell_grant_accepts_only_a_local_group_of_spell_references() {
    let mut source = json!({"choices":[{"id":"learn","min":1,"max":1,
        "options":[{"id":"note","entry":{"target":"spell.glasswork.prism-ray"}}]}],
        "spellGrants":[{"version":1,"targetChoice":"learn","minLevel":1,"edition":"2024",
            "ability":"int","castWithSlots":true,"freeComponents":"normal","freeConcentration":"normal"}]});
    let valid = validate_data("feat", &source, "/data");
    assert!(valid.is_empty(), "{valid:?}");
    source["choices"][0]["options"][0]["entry"]["target"] = json!("feature.glasswork.prism");
    assert!(!validate_data("feat", &source, "/data").is_empty());
}

#[test]
fn an_outcome_window_requires_an_operational_effect_and_one_clock() {
    let mut spell = json!({"level":0,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"touch"},
        "components":{"verbal":true},"duration":{"kind":"instantaneous"},"concentration":false,
        "castEffectWindow":{"version":1,"on":"attackHit","until":"endOfCasterNextTurn"}});
    assert!(!validate_data("spell", &spell, "/data").is_empty());
    spell["rules"] = json!({"version":1,"trigger":"effectApplied","contributions":[
        {"stat":"movement.all","operation":"add","value":{"op":"constant","value":-10}}]});
    let valid = validate_data("spell", &spell, "/data");
    assert!(valid.is_empty(), "{valid:?}");
    spell["concentration"] = json!(true);
    assert!(!validate_data("spell", &spell, "/data").is_empty());
    spell["castEffectWindow"]
        .as_object_mut()
        .unwrap()
        .remove("until");
    assert!(validate_data("spell", &spell, "/data").is_empty());
    spell["castEffectWindow"]["rounds"] = json!(10);
    assert!(!validate_data("spell", &spell, "/data").is_empty());
    spell["concentration"] = json!(false);
    assert!(validate_data("spell", &spell, "/data").is_empty());
    spell["castEffectWindow"]["until"] = json!("startOfCasterNextTurn");
    assert!(!validate_data("spell", &spell, "/data").is_empty());
    spell["castEffectWindow"]
        .as_object_mut()
        .unwrap()
        .remove("until");
    for invalid in [0, 1001] {
        spell["castEffectWindow"]["rounds"] = json!(invalid);
        assert!(!validate_data("spell", &spell, "/data").is_empty());
    }
    spell["castEffectWindow"]["rounds"] = json!(10);
    spell["castEffectWindow"]["on"] = json!("automaticAttack");
    assert!(!validate_data("spell", &spell, "/data").is_empty());
}

#[test]
fn an_armor_floor_is_a_bounded_effect_contribution() {
    let mut spell = json!({"level":2,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"touch"},
        "components":{"verbal":true},"duration":{"kind":"timed","amount":1,"unit":"hour","endsOn":["elapsed"]},"concentration":false,
        "rules":{"version":1,"trigger":"effectApplied","contributions":[
            {"stat":"armor.class","operation":"minimum","value":{"op":"constant","value":17}}]}});
    let valid = validate_data("spell", &spell, "/data");
    assert!(valid.is_empty(), "{valid:?}");
    spell["rules"]["contributions"][0]["value"]["value"] = json!(31);
    assert!(!validate_data("spell", &spell, "/data").is_empty());
    spell["rules"]["contributions"][0]["value"]["value"] = json!(17);
    spell["rules"]["contributions"][0]["stat"] = json!("movement.all");
    assert!(!validate_data("spell", &spell, "/data").is_empty());
}

#[test]
fn material_parts_and_optional_timing_are_limited_to_executable_combinations() {
    let mut spell = json!({"level":1,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"touch"},
        "components":{},"duration":{"kind":"instantaneous"},"concentration":false});
    for (material, valid) in [
        (
            json!({"description":"resina","consumed":false,"optionalConsumption":true,"consumptionTiming":"effectEnd"}),
            true,
        ),
        (
            json!({"description":"resina","consumed":false,"consumptionTiming":"effectEnd"}),
            false,
        ),
        (
            json!({"description":"Vetro e resina","parts":[{"description":"vetro","consumed":false},{"description":"resina"}],"consumed":true}),
            true,
        ),
        (
            json!({"description":"Vetro","parts":[{"description":"vetro","consumed":false}],"consumed":true}),
            false,
        ),
        (
            json!({"description":"Vetro e resina","parts":[{"description":"vetro","item":{"target":"item.test.glass"}},{"description":"resina"}],"perRecipientIncludingCaster":true,"consumed":true}),
            true,
        ),
        (
            json!({"description":"resina","consumed":true,"optionalConsumption":true,"consumptionTiming":"effectEnd"}),
            true,
        ),
        (
            json!({"description":"resina","consumed":true,"optionalConsumption":true,"consumptionTiming":"sequenceCompletion"}),
            false,
        ),
        (
            json!({"description":"vetro","consumed":true,"perRecipientIncludingCaster":true}),
            false,
        ),
        (
            json!({"description":"vetro","parts":[{"description":"vetro"}],"consumed":true,"consumptionTiming":"laterUse"}),
            false,
        ),
    ] {
        spell["components"]["material"] = material;
        let errors = validate_data("spell", &spell, "/data");
        assert_eq!(errors.is_empty(), valid, "{spell}: {errors:?}");
    }
}

#[test]
fn acquired_concentration_checks_limit_triggers_and_spell_filters() {
    use grimoria_compendium::domain_schema::{references, validate_data};
    let definition = |rule| json!({"concentrationCheck": rule});
    let passive = json!({"version":1,"on":"damage","benefit":"maintain","spell":{"target":"spell.demo.beacon"}});
    for kind in ["feature", "feat", "option", "trait"] {
        let data = definition(passive.clone());
        assert!(validate_data(kind, &data, "/data").is_empty(), "{kind}");
        assert_eq!(references(&data).len(), 1);
    }
    for rule in [
        json!({"version":1,"on":"damage","benefit":"maintain","allSpells":true}),
        json!({"version":1,"on":"damage","benefit":"advantage"}),
        json!({"version":1,"on":"anySave","benefit":"advantage"}),
        json!({"version":1,"on":"damage","benefit":"maintain","school":"conjuration"}),
    ] {
        assert!(validate_data("feat", &definition(rule), "/data").is_empty());
    }
    for rule in [
        json!({"version":1,"on":"damage","benefit":"maintain","allSpells":true,"school":"conjuration"}),
        json!({"version":1,"on":"damage","benefit":"advantage","allSpells":true}),
        json!({"version":1,"on":"anySave","benefit":"maintain","school":"conjuration"}),
        json!({"version":1,"on":"damage","benefit":"maintain"}),
        json!({"version":2,"on":"damage","benefit":"advantage"}),
        json!({"version":1,"on":"damage","benefit":"maintain","school":"CON"}),
        json!({"version":1,"on":"damage","benefit":"maintain","spell":{"target":"feat.demo.other"}}),
        json!({"version":1,"on":"damage","benefit":"maintain","spell":{"target":"spell.demo.beacon"},"school":"illusion"}),
    ] {
        assert!(!validate_data("feat", &definition(rule), "/data").is_empty());
    }
}

#[test]
fn legacy_focused_casting_requires_the_original_pack_content() {
    let feature = "feature.tasha.classfeature-spellcaster-sidekick-tce-20-focused-casting";
    let mut pack = json!({
        "manifest": {
            "schemaVersion": 1, "id": "official.tasha", "name": "Synthetic pack",
            "version": "1.6.0-alpha.3", "languages": ["en"], "dependencies": [],
            "sources": [{"id":"tasha","name":"Synthetic source","edition":"2014","family":"tce"}]
        },
        "entries": [{
            "id": feature, "kind": "feature", "source": "tasha", "revision": 8, "visibility": "public",
            "data": {"concentrationCheck":{"version":1,"on":"damage","benefit":"maintain"}},
            "translations": {"en":{"name":"Steady hands","description":"An invented feature."}},
            "relations": []
        }]
    });
    for (pack_id, version, revision) in [
        ("official.tasha", "1.6.0-alpha.2", 7),
        ("official.tasha", "1.6.0-alpha.3", 8),
        ("official.tasha", "1.6.0-alpha.4", 9),
        ("homebrew.fixture", "1.6.0-alpha.3", 8),
    ] {
        pack["manifest"]["id"] = json!(pack_id);
        pack["manifest"]["version"] = json!(version);
        pack["entries"][0]["revision"] = json!(revision);
        let errors = grimoria_compendium::parse_pack(&pack).unwrap_err();
        assert!(
            errors.iter().any(|error| {
                error.code == "domain_schema" && error.path == "/entries/0/data/concentrationCheck"
            }),
            "{errors:?}"
        );
    }
    pack["entries"][0]["data"]["concentrationCheck"]["allSpells"] = json!(true);
    grimoria_compendium::parse_pack(&pack).unwrap();
}

#[test]
fn a_ritual_grant_is_distinct_from_an_ordinary_free_cast() {
    let grant = json!({"version":1,"ritualOnly":true,"target":"spell.demo.whisper","minLevel":1,
        "edition":"2014","castWithSlots":false,"freeComponents":"normal","freeConcentration":"normal"});
    let validate = |g| validate_data("feature", &json!({"spellGrants":[g]}), "/data");
    assert!(validate(grant.clone()).is_empty());
    let mut with_ability = grant.clone();
    with_ability["ability"] = json!("wis");
    assert!(validate(with_ability).is_empty());
    for (field, invalid) in [
        ("ritualOnly", json!(false)),
        ("freeLevel", json!(2)),
        ("resource", json!({"target":"resource.demo.pool"})),
        ("castWithSlots", json!(true)),
    ] {
        let mut malformed = grant.clone();
        malformed[field] = invalid;
        assert!(!validate(malformed).is_empty(), "{field}");
    }
}

#[test]
fn an_always_prepared_grant_uses_the_revised_preparation_rule() {
    let grant = json!({"version":1,"alwaysPrepared":true,"target":"spell.demo.whisper","minLevel":1,
        "edition":"2024","ability":"wis","castWithSlots":true,"freeComponents":"without-material","freeConcentration":"none"});
    let validate = |g| validate_data("trait", &json!({"spellGrants":[g]}), "/data");
    assert!(validate(grant.clone()).is_empty());
    for (field, invalid) in [
        ("alwaysPrepared", json!(false)),
        ("edition", json!("2014")),
        ("ritualOnly", json!(true)),
    ] {
        let mut malformed = grant.clone();
        malformed[field] = invalid;
        if field == "ritualOnly" {
            malformed["castWithSlots"] = json!(false);
        }
        assert!(!validate(malformed).is_empty(), "{field}");
    }
}

#[test]
fn fixed_summon_caster_clock_matches_the_spell_duration() {
    let source = json!({
        "level":4,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"distance","feet":60},"components":{"verbal":true},
        "concentration":true,"duration":{"kind":"timed","amount":1,"unit":"hour","endsOn":["elapsed","concentration-lost"]},
        "summon":{
            "version":1,"initiative":"afterController","rangeFeet":60,
            "statBlock":{"packId":"demo.brasswork","packVersion":"1.0.0",
                         "entryId":"creature.brasswork.fixture-spirit","revision":1},
            "durationMinutes":60,"durationAnchor":"caster","concentrationEnd":"dismiss",
            "persistsBetweenEncounters":true
        }
    });
    let issues = validate_data("spell", &source, "/data");
    assert!(issues.is_empty(), "{issues:?}");

    let mut equivalent = source.clone();
    equivalent["castDurationSteps"] = json!([{
        "at":5,"concentration":true,"duration":{"kind":"timed","amount":60,"unit":"minute","endsOn":["elapsed","concentration-lost"]}
    }]);
    let issues = validate_data("spell", &equivalent, "/data");
    assert!(issues.is_empty(), "{issues:?}");

    for (pointer, value) in [
        ("/duration", json!({"kind":"instantaneous"})),
        (
            "/duration",
            json!({"kind":"timed","amount":60,"unit":"turn","endsOn":["elapsed","concentration-lost"]}),
        ),
        ("/duration/amount", json!(2)),
        ("/duration/endsOn", json!(["elapsed"])),
        ("/concentration", json!(false)),
        ("/summon/concentrationEnd", json!("loseControl")),
        ("/summon/durationMinutes", json!(30)),
        ("/summon/durationAnchor", json!("encounter")),
    ] {
        let mut malformed = source.clone();
        *malformed.pointer_mut(pointer).unwrap() = value;
        assert!(
            !validate_data("spell", &malformed, "/data").is_empty(),
            "{pointer}"
        );
    }

    let mut malformed = equivalent;
    malformed["castDurationSteps"][0]["concentration"] = json!(false);
    assert!(!validate_data("spell", &malformed, "/data").is_empty());
    malformed["castDurationSteps"][0]["concentration"] = json!(true);
    malformed["castDurationSteps"][0]["duration"]["amount"] = json!(1);
    assert!(!validate_data("spell", &malformed, "/data").is_empty());

    let mut missing_duration = source.clone();
    missing_duration["summon"]
        .as_object_mut()
        .unwrap()
        .remove("durationMinutes");
    assert!(!validate_data("spell", &missing_duration, "/data").is_empty());

    let mut variant = source.clone();
    let provider = variant["summon"]
        .as_object_mut()
        .unwrap()
        .remove("statBlock")
        .unwrap();
    variant["summon"]["variants"] =
        json!([{"id":"one","name":"Variante sintetica","statBlock":provider}]);
    assert!(!validate_data("spell", &variant, "/data").is_empty());
    variant["summon"]
        .as_object_mut()
        .unwrap()
        .remove("durationAnchor");
    assert!(validate_data("spell", &variant, "/data").is_empty());

    let item = json!({"rarity":"uncommon","summon":source["summon"]});
    assert!(!validate_data("magic-item", &item, "/data").is_empty());

    let mut legacy = source;
    legacy["summon"]
        .as_object_mut()
        .unwrap()
        .remove("durationAnchor");
    legacy["duration"]["amount"] = json!(2);
    let issues = validate_data("spell", &legacy, "/data");
    assert!(issues.is_empty(), "{issues:?}");
    let profile: grimoria_compendium::summons::Definition =
        serde_json::from_value(legacy["summon"].clone()).unwrap();
    assert!(!profile.tracks_caster_duration());
    assert!(
        serde_json::to_value(profile)
            .unwrap()
            .get("durationAnchor")
            .is_none()
    );
}

#[test]
fn one_shot_physical_dice_use_supported_saving_throw_scopes() {
    let data = |scopes, consume| {
        json!({
            "level":0,"castingTime":{"amount":1,"unit":"action"},"range":{"kind":"self"},
            "components":{"verbal":true},"duration":{"kind":"instantaneous"},"concentration":false,
            "castEffectWindow":{"version":1,"on":"failedSave","until":"endOfCasterNextTurn"},
            "effectLifecycle":{"version":1,"physicalRollBonus":{
                "scopes":scopes,"count":1,"sides":4,"sign":"subtract","consume":consume
            }}
        })
    };
    for scopes in [
        json!(["save"]),
        json!(["concentration"]),
        json!(["save", "concentration"]),
    ] {
        assert!(validate_data("spell", &data(scopes, "nextEligibleRoll"), "/data").is_empty());
    }
    for scopes in [json!(["attack"]), json!(["save", "abilityCheck"])] {
        assert!(!validate_data("spell", &data(scopes, "nextEligibleRoll"), "/data").is_empty());
    }
    assert!(!validate_data("spell", &data(json!(["save"]), "onRequest"), "/data").is_empty());
}
