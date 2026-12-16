use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::*;
use crate::{Pack, parse_pack, validate_relations};

const FIXTURE: &str =
    include_str!("../../../../contracts/compendium/domains/lantern-atlas.fixture.json");

fn atlas() -> Pack {
    let source = serde_json::from_str(FIXTURE).unwrap();
    parse_pack(&source).expect("all fixture entries satisfy their category contract")
}

fn find<'a>(pack: &'a Pack, id: &str) -> &'a Entry {
    pack.entries.iter().find(|e| e.id == id).unwrap()
}

fn invalid(kind: &str, data: &Value) -> Vec<ValidationError> {
    let errors = validate_data(kind, data, "/data");
    assert!(!errors.is_empty(), "unexpectedly valid {kind}");
    errors
}

#[test]
fn equipment_units_require_their_own_measurements() {
    let daily =
        json!({"pricePeriod":"day","cost":{"amount":5,"currency":{"target":"currency.demo.coin"}}});
    let full = json!({"weightWhen":"full","weightLb":2.5});
    for valid in [&daily, &full] {
        assert!(validate_data("equipment", valid, "/data").is_empty());
    }
    invalid("equipment", &json!({"weightWhen":"full"}));
    invalid("equipment", &json!({"pricePeriod":"day"}));
    invalid("equipment", &json!({"weightLb":2,"weightWhen":"unknown"}));
    invalid(
        "equipment",
        &json!({"pricePeriod":"hour","cost":daily["cost"]}),
    );
}

#[test]
fn nested_packages_can_share_contents_but_cannot_recreate_themselves() {
    let mut source: Value = serde_json::from_str(FIXTURE).unwrap();
    let entries = source["entries"].as_array_mut().unwrap();
    let template = entries
        .iter()
        .find(|row| row["kind"] == "equipment")
        .unwrap()
        .clone();
    let first = entries.len();
    for (name, children) in [
        ("case", &["paper", "ink"][..]),
        ("paper", &["bundle"][..]),
        ("ink", &["bundle"][..]),
        ("bundle", &["stand"][..]),
    ] {
        let mut item = template.clone();
        item["id"] = json!(format!("equipment.lantern.{name}"));
        let grants = children
            .iter()
            .map(|child| {
                json!({
                    "kind":"entry","entry":{"target":format!("equipment.lantern.{child}")}
                })
            })
            .collect::<Vec<_>>();
        item["data"] = json!({"fixedPackage":true, "grants":grants});
        item["relations"] = json!([]);
        entries.push(item);
    }
    let pack = parse_pack(&source).expect("two distinct packages can grant the same sealed item");
    assert!(validate_relations(&pack, &BTreeMap::new()).is_empty());
    for target in ["bundle", "case"] {
        source["entries"][first + 3]["data"]["grants"][0]["entry"]["target"] =
            json!(format!("equipment.lantern.{target}"));
        let errors =
            parse_pack(&source).expect_err("cyclic contents must fail before installation");
        assert_eq!(errors[0].code, "package_cycle");
        assert!(errors[0].path.ends_with("/entry/target"));
    }
}

#[test]
fn every_category_has_an_installable_original_example() {
    let pack = atlas();
    let errors = validate_relations(&pack, &BTreeMap::new());
    assert!(errors.is_empty(), "{errors:?}");
    let expected: BTreeSet<_> = KINDS.iter().copied().collect();
    let found = pack.entries.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(expected, found);
    let schema: Value = serde_json::from_str(DATA_SCHEMA).unwrap();
    let kinds = schema["x-entry-kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(expected, kinds);
}

#[test]
fn class_and_subclass_preserve_the_level_that_grants_a_feature_or_choice() {
    let pack = atlas();
    let class = &find(&pack, "class.lantern.keeper").data;
    let levels: Vec<_> = class["levels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["level"].as_u64().unwrap())
        .collect();
    assert_eq!(levels, (1..=20).collect::<Vec<_>>());
    let reference = &class["levels"][4]["subclasses"][0]["target"];
    let subclass = &find(&pack, reference.as_str().unwrap()).data;
    assert_eq!(subclass["levels"][0]["level"], 5);
    assert_eq!(
        subclass["levels"][0]["features"][0]["target"],
        "feature.lantern.fold"
    );
    assert_eq!(
        invalid("class", &json!({"levels":[{"level":3},{"level":3}]}))[0].path,
        "/data/levels/1/level"
    );
    invalid(
        "subclass",
        &json!({"parent":{"target":"feat.lantern.reread"},"levels":[{"level":3}]}),
    );
}

#[test]
fn armor_training_import_requires_distinct_and_resolvable_category_targets() {
    let mut pack = atlas();
    let index = pack
        .entries
        .iter()
        .position(|row| row.kind == "class")
        .unwrap();
    let mut profile = json!({"version":1,"policy":"revised","proficiencies":{
        "light":{"target":"proficiency.mist.cloth"},"medium":{"target":"proficiency.mist.hide"},
        "heavy":{"target":"proficiency.mist.steel"},"shield":{"target":"shield.mist.ward"}
    }});
    let dependencies = BTreeMap::from([
        (
            "proficiency.mist.cloth".to_owned(),
            "proficiency".to_owned(),
        ),
        ("proficiency.mist.hide".to_owned(), "proficiency".to_owned()),
        (
            "proficiency.mist.steel".to_owned(),
            "proficiency".to_owned(),
        ),
        ("shield.mist.ward".to_owned(), "shield".to_owned()),
    ]);
    pack.entries[index].data["armorTraining"] = profile.clone();
    assert!(validate_data("class", &pack.entries[index].data, "/data").is_empty());
    assert!(validate_relations(&pack, &dependencies).is_empty());
    assert!(
        validate_relations(&pack, &BTreeMap::new())
            .iter()
            .any(|issue| {
                issue.code == "unresolved_reference"
                    && issue
                        .path
                        .ends_with("/armorTraining/proficiencies/shield/target")
            })
    );
    profile["proficiencies"]["heavy"] = profile["proficiencies"]["light"].clone();
    pack.entries[index].data["armorTraining"] = profile;
    assert_eq!(
        invalid("class", &pack.entries[index].data)[0].path,
        "/data/armorTraining/proficiencies"
    );
    pack.entries[index].data["armorTraining"]["proficiencies"]["shield"]["target"] =
        json!("proficiency.mist.hinge");
    assert!(
        invalid("class", &pack.entries[index].data)
            .iter()
            .any(|issue| {
                issue.code == "domain_schema"
                    && issue
                        .path
                        .ends_with("/armorTraining/proficiencies/shield/target")
            })
    );
}

#[test]
fn lineage_and_species_have_independent_benefits_and_feats_can_nest_choices() {
    let pack = atlas();
    let species = &find(&pack, "species.lantern.vellum").data;
    let lineage = &find(&pack, "lineage.lantern.reed").data;
    assert_eq!(lineage["parent"]["target"], "species.lantern.vellum");
    assert_ne!(
        lineage["grants"][0]["entry"]["target"],
        species["traits"][0]["target"]
    );
    let mut feat = find(&pack, "feat.lantern.branch").data.clone();
    let typed = references(&feat);
    assert!(typed.contains(&(
        "/choices/0/options/0/choices/0/options/1/entry/target".to_owned(),
        "trait.lantern.corner".to_owned()
    )));
    feat["choices"][0]["options"][0]["choices"][0]["max"] = json!(3);
    assert_eq!(
        invalid("feat", &feat)[0].path,
        "/data/choices/0/options/0/choices/0/max"
    );
    invalid(
        "feat",
        &json!({"prerequisites":[{"kind":"ability","minimum":12}]}),
    );
}

#[test]
fn spell_area_placement_and_termination_have_independent_contracts() {
    let pack = atlas();
    let mut cone = find(&pack, "spell.lantern.fan").data.clone();
    cone["area"].as_object_mut().unwrap().remove("origin");
    invalid("spell", &cone);
    cone["area"]["origin"] = json!("caster");
    cone["area"]["orientation"] = json!("none");
    invalid("spell", &cone);
    let mut persistent = find(&pack, "spell.lantern.pool").data.clone();
    assert_eq!(persistent["area"]["origin"], "point");
    assert_eq!(
        persistent["duration"]["endsOn"],
        json!(["elapsed", "concentration-lost", "dismissed"])
    );
    persistent["duration"]
        .as_object_mut()
        .unwrap()
        .remove("endsOn");
    invalid("spell", &persistent);
}

#[test]
fn original_turn_effect_declaration_rejects_unscoped_factors_and_extra_magic() {
    let mut spell = json!({
        "level":1,"range":{"kind":"touch"},"castingTime":{"amount":1,"unit":"action"},
        "duration":{"kind":"timed","amount":1,"unit":"minute","endsOn":["elapsed"]},"components":{},
        "concentration":false,
        "rules":{"version":1,"trigger":"effectApplied","contributions":[{
            "stat":"movement.all","operation":"multiplyPercent","value":{"op":"constant","value":150}
        }]},"effectLifecycle":{"version":1,"additionalAction":{"choices":["dodge","dash"]}}
    });
    let errors = validate_data("spell", &spell, "/data");
    assert!(errors.is_empty(), "{errors:?}");
    let mut source: Value = serde_json::from_str(FIXTURE).unwrap();
    let original = source["entries"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|entry| entry["id"] == "spell.lantern.fan")
        .unwrap();
    original["data"] = spell.clone();
    let pack = parse_pack(&source).expect("the original supplement can publish the declaration");
    assert_eq!(find(&pack, "spell.lantern.fan").data, spell);
    let definition = |data: &Value| {
        serde_json::from_value::<crate::rules::Definition>(data["rules"].clone()).unwrap()
    };
    assert!(definition(&spell).validate().is_ok());
    let mut wrong = spell.clone();
    wrong["rules"]["trigger"] = json!("activate");
    invalid("spell", &wrong);
    assert!(definition(&wrong).validate().is_err());
    wrong = spell.clone();
    wrong["rules"]["contributions"][0]["value"]["value"] = json!(301);
    invalid("spell", &wrong);
    assert!(definition(&wrong).validate().is_err());
    spell["effectLifecycle"]["additionalAction"]["choices"] = json!(["dash", "dash"]);
    assert!(
        invalid("spell", &spell)
            .iter()
            .any(|error| error.path == "/data/effectLifecycle/additionalAction/choices")
    );
    spell["effectLifecycle"]["additionalAction"]["choices"] = json!(["cast"]);
    assert!(
        invalid("spell", &spell)
            .iter()
            .any(|error| error.path == "/data/effectLifecycle/additionalAction/choices/0")
    );
}

#[test]
fn choice_objects_with_a_repeated_id_are_still_rejected() {
    let pack = atlas();
    let mut feat = find(&pack, "feat.lantern.branch").data.clone();
    let options = feat["choices"][0]["options"].as_array_mut().unwrap();
    assert_ne!(options[0]["id"], options[1]["id"]);
    options[1]["id"] = options[0]["id"].clone();
    assert!(
        invalid("feat", &feat)
            .iter()
            .any(|error| error.path == "/data/choices/0/options/1/id")
    );
}

#[test]
fn inventory_instances_share_a_revision_and_cannot_store_instance_state_in_the_catalog() {
    let pack = atlas();
    let item = find(&pack, "magic-item.lantern.reel");
    let instance_a = json!({"definition":item.id,"revision":item.revision,"currentCharges":0});
    let instance_b = json!({"definition":item.id,"revision":item.revision,"currentCharges":2});
    for instance in [instance_a, instance_b] {
        let resolved = find(&pack, instance["definition"].as_str().unwrap());
        assert_eq!(json!(resolved.revision), instance["revision"]);
        assert_eq!(resolved.data["charges"]["maximum"], 3);
    }
    let mut invalid_state = item.data.clone();
    invalid_state["charges"]["current"] = json!(0);
    invalid("magic-item", &invalid_state);
}

#[test]
fn token_projection_omits_encounter_statistics_and_nested_private_fields() {
    let pack = atlas();
    let mut moth = find(&pack, "creature.lantern.moth").clone();
    assert_eq!(moth.data["statBlock"]["traits"][0]["name"], "Quiet pages");
    assert_eq!(
        moth.data["statBlock"]["actions"][0]["entry"]["target"],
        "action.lantern.flick"
    );
    // Even malformed stored JSON cannot expand the allowlisted token projection.
    moth.data["vtt"]["secret"] = json!("Hidden from the map");
    moth.data["vtt"]["footprint"]["secret"] = json!(true);
    invalid("creature", &moth.data);
    assert_eq!(
        serde_json::to_value(creature_token(&moth).unwrap()).unwrap(),
        json!({"entryId":moth.id,"revision":3,"size":"small","footprint":{"width":1,"height":1}})
    );
    assert!(creature_token(find(&pack, "spell.lantern.pool")).is_none());
}

#[test]
fn table_rows_keep_their_order_and_condition_points_to_a_localized_effect_definition() {
    let pack = atlas();
    let condition = find(&pack, "condition.lantern.creased");
    assert_eq!(condition.translations["it"].name, "Piegatura");
    assert_eq!(
        find(
            &pack,
            condition.data["effects"][0]["target"].as_str().unwrap()
        )
        .kind,
        "effect"
    );
    let mut table = find(&pack, "table.lantern.visitors").data.clone();
    assert_eq!(table["rows"][0]["cells"][0], "Dawn");
    assert_eq!(
        table["rows"][1]["references"][0]["target"],
        "npc.lantern.cartographer"
    );
    table["rows"][0]["cells"] = json!(["single"]);
    assert_eq!(invalid("table", &table)[0].path, "/data/rows/0/cells");
}

#[test]
fn creature_token_assets_must_be_safe_paths_declared_in_this_release() {
    let source: Value = serde_json::from_str(FIXTURE).unwrap();
    let mut value = json!({
        "manifest":source["manifest"],
        "entries":[source["entries"].as_array().unwrap().iter().find(|e|e["kind"]=="npc").unwrap()]
    });
    let field = "/entries/0/data/vtt/tokenAsset";
    let token = "assets/tokens/surveyor.png";
    value["entries"][0]["data"]["vtt"]["tokenAsset"] = json!(token);
    let diagnostics = parse_pack(&value).expect_err("missing asset");
    assert!(
        diagnostics
            .iter()
            .any(|e| e.path == field && e.code == "unknown_asset"),
        "{diagnostics:?}"
    );
    value["manifest"]["assets"] = json!([{"path":token,"sha256":"0".repeat(64)}]);
    let parsed = parse_pack(&value).expect("declared manifest asset");
    assert_eq!(
        creature_token(&parsed.entries[0]).unwrap().token_asset,
        Some(token)
    );
    value["entries"][0]["data"]["vtt"]["tokenAsset"] = json!("assets/../hidden.png");
    assert!(
        parse_pack(&value)
            .unwrap_err()
            .iter()
            .any(|e| e.code == "domain_value" && e.path == field)
    );
}

#[test]
fn charge_recovery_and_last_use_are_bounded_by_the_physical_die() {
    let charges = json!({"maximum":9,"recharge":"dawn","recoveryRoll":{"count":1,"sides":4,"bonus":-1},
                          "lastUse":{"effect":"disableCharges","roll":{"sides":20,"equals":1}}});
    assert!(validate_data("magic-item", &json!({"charges":charges}), "/data").is_empty());
    for (field, value) in [
        ("/recoveryRoll/bonus", json!(-2)),
        ("/lastUse/roll/equals", json!(21)),
        ("/recharge", json!("short-rest")),
    ] {
        let mut bad = charges.clone();
        *bad.pointer_mut(field).unwrap() = value;
        invalid("magic-item", &json!({"charges":bad}));
    }
    let mut conflicting = charges;
    conflicting["amount"] = json!(1);
    invalid("magic-item", &json!({"charges":conflicting}));
}

#[test]
fn creature_action_profiles_resolve_indices_and_identities_within_the_pinned_block() {
    let pack = atlas();
    let mut data = pack
        .entries
        .iter()
        .find(|e| e.kind == "creature")
        .unwrap()
        .data
        .clone();
    let block = &mut data["statBlock"];
    let catalog_action = block["actions"][0].clone();
    block["legendaryActions"] = json!([catalog_action]);
    block["actionEconomy"] = json!({"version":1,"recharge":[{"id":"echo","section":"actions","index":0,"minimum":5}],
                                    "legendary":{"maximum":3,"lairMaximum":4,"actions":[{"id":"step","index":0,"cost":2}]}});
    let errors = validate_data("creature", &data, "/data");
    assert!(errors.is_empty(), "{errors:?}");
    for (field, value) in [
        ("/legendary/lairMaximum", json!(1)),
        ("/legendary/actions/0/cost", json!(4)),
        ("/recharge/0/index", json!(255)),
        ("/legendary/actions/0/id", json!("echo")),
    ] {
        let mut bad = data.clone();
        *bad["statBlock"]["actionEconomy"]
            .pointer_mut(field)
            .unwrap() = value;
        invalid("creature", &bad);
    }
}

#[test]
fn standard_physical_attacks_require_unique_typed_action_sources() {
    let data = json!({"statBlock":{
        "actions":[{"name":"Sintesi","description":"Attacco fisico.",
            "damage":[{"dice":{"count":2,"sides":6},
                "type":{"target":"damage-type.fixture.damagetype-force"}}]}],
        "actionEconomy":{"version":1,"physicalAttacks":[{
            "id":"synthetic","rangeFeet":30,
            "attack":{"actionIndex":0,"modifier":4,"mode":"ranged","source":"spellAttack"}
        }]}
    }});
    assert!(validate_data("creature", &data, "/data").is_empty());
    for (field, value) in [
        (
            "/statBlock/actionEconomy/physicalAttacks/0/attack/actionIndex",
            json!(1),
        ),
        (
            "/statBlock/actionEconomy/physicalAttacks/0/attack/source",
            json!("meleeWeapon"),
        ),
        (
            "/statBlock/actionEconomy/physicalAttacks/0/rangeFeet",
            json!(0),
        ),
        ("/statBlock/actions/0/damage", json!([])),
    ] {
        let mut bad = data.clone();
        *bad.pointer_mut(field).unwrap() = value;
        invalid("creature", &bad);
    }
    let mut conflicting = data;
    conflicting["statBlock"]["actionEconomy"]["recharge"] =
        json!([{"id":"other","section":"actions","index":0,"minimum":5}]);
    invalid("creature", &conflicting);
}

#[test]
fn study_and_recovery_profiles_require_their_authoritative_sources() {
    let study = json!({
        "version":1, "classes":[{"target":"class.lantern.keeper"}],
        "spells":[{"target":"spell.lantern.pool"}], "extendsClassList":false,
        "minutes":1, "charges":1
    });
    let book =
        json!({"attunement":true,"charges":{"maximum":3,"recharge":"dawn"},"spellbookStudy":study});
    assert!(validate_data("magic-item", &book, "/data").is_empty());
    let mut broken = book;
    broken["attunement"] = json!(false);
    invalid("magic-item", &broken);
    let mut source = json!({"resourceRecovery":{
        "version":1,"trigger":"spendSpellSlot","resource":{"target":"feature.lantern.song"}
    }});
    assert!(validate_data("feature", &source, "/data").is_empty());
    source["resourceRecovery"]["resource"]["target"] = json!("item.lantern.coins");
    invalid("feature", &source);
    let mut effect = json!({"restReduction":{
        "version":1,"stat":"str","restoration":"longAfterSourceCondition",
        "blockingCondition":"poisoned","blockingEffect":{"target":"effect.lantern.cloud"}
    }});
    assert!(validate_data("effect", &effect, "/data").is_empty());
    effect["restReduction"]
        .as_object_mut()
        .unwrap()
        .remove("blockingEffect");
    invalid("effect", &effect);
}

#[test]
fn acquired_resource_conversions_require_distinct_options_and_exact_pool_targets() {
    let data = json!({"resourceConversions":{"version":1,"options":[
        {"id":"turn-crystal", "spend":{"pool":{"kind":"spellSlot","kindFilter":"either"},"amount":1},
         "grant":{"pool":{"kind":"acquiredResource","target":"resource.lantern.crystal"},"amount":1,"capacity":"recover"},
         "requires":{"destination":"empty"},"frequency":"onceOnOwnTurn","rest":"beforeRecovery"},
        {"id":"long-slot", "spend":{"pool":{"kind":"acquiredResource","target":"resource.lantern.crystal"},"amount":1},
         "grant":{"pool":{"kind":"spellSlot","kindFilter":"standard","level":1},"amount":1,"capacity":"extraSlot","expires":"whenSpent"},
         "frequency":"oncePerLongRest","rest":"unavailable"}
    ]}});
    assert!(validate_data("feature", &data, "/data").is_empty());
    assert_eq!(
        crate::domain_schema::references(&data),
        [
            (
                "/resourceConversions/options/0/grant/pool/target".to_owned(),
                "resource.lantern.crystal".to_owned()
            ),
            (
                "/resourceConversions/options/1/spend/pool/target".to_owned(),
                "resource.lantern.crystal".to_owned()
            ),
        ]
    );
    for (path, value) in [
        ("/options/1/id", json!("turn-crystal")),
        ("/options/0/spend/amount", json!(0)),
        (
            "/options/0/grant/pool/target",
            json!("item.lantern.crystal"),
        ),
        ("/options/1/grant/pool/kindFilter", json!("pact")),
        ("/options/1/grant/expires", Value::Null),
        ("/options/0/frequency", json!("dawn")),
    ] {
        let mut bad = data.clone();
        *bad["resourceConversions"].pointer_mut(path).unwrap() = value;
        invalid("feature", &bad);
    }
    let mut duplicate = data.clone();
    let mut option = duplicate["resourceConversions"]["options"][0].clone();
    option["id"] = json!("renamed-crystal");
    duplicate["resourceConversions"]["options"]
        .as_array_mut()
        .unwrap()
        .push(option);
    invalid("feature", &duplicate);
    let mut mixed = data;
    mixed["resourceRecovery"] = json!({"version":1,"trigger":"spendSpellSlot","resource":{"target":"resource.lantern.crystal"}});
    invalid("feature", &mixed);
}

#[test]
fn rest_reduction_accepts_independent_physical_amount_bounds() {
    let mut profile = json!({"restReduction":{
        "version":1,"stat":"hpMaximum","restoration":"long","minimum":10,"maximumAmount":24
    }});
    assert!(validate_data("effect", &profile, "/data").is_empty());
    for minimum in [4, 24] {
        profile["restReduction"]["minimumAmount"] = json!(minimum);
        assert!(validate_data("effect", &profile, "/data").is_empty());
    }
    profile["restReduction"]["minimumAmount"] = json!(0);
    invalid("effect", &profile);
    profile["restReduction"]["minimumAmount"] = json!(25);
    assert!(
        invalid("effect", &profile)
            .iter()
            .any(|error| error.code == "domain_value"
                && error.path == "/data/restReduction/minimumAmount")
    );
    profile["restReduction"]
        .as_object_mut()
        .unwrap()
        .remove("maximumAmount");
    assert!(validate_data("effect", &profile, "/data").is_empty());
}

#[test]
fn magic_reduction_remedies_require_a_unique_spell_and_an_independent_reduction() {
    let reduction = json!({"restReduction":{
        "version":1,"stat":"str","restoration":"manual",
        "restorableByMagic":[
            {"spell":{"target":"spell.lantern.touch"}},
            {"spell":{"target":"spell.lantern.remedy"},"attestEquivalent":true}
        ]
    }});
    assert!(validate_data("effect", &reduction, "/data").is_empty());
    assert!(references(&reduction).contains(&(
        "/restReduction/restorableByMagic/1/spell/target".into(),
        "spell.lantern.remedy".into()
    )));
    let mut duplicate = reduction.clone();
    duplicate["restReduction"]["restorableByMagic"][1]["spell"]["target"] =
        json!("spell.lantern.touch");
    assert!(
        invalid("effect", &duplicate)
            .iter()
            .any(|error| error.code == "domain_value"
                && error.path == "/data/restReduction/restorableByMagic/1/spell/target")
    );
    let mut wrong_kind = reduction.clone();
    wrong_kind["restReduction"]["restorableByMagic"][1]["spell"]["target"] =
        json!("effect.lantern.cloud");
    invalid("effect", &wrong_kind);
    for restoration in ["sourceConditionEnds", "longAfterSourceCondition"] {
        let mut linked = reduction.clone();
        linked["restReduction"]["restoration"] = json!(restoration);
        linked["restReduction"]["blockingCondition"] = json!("poisoned");
        linked["restReduction"]["blockingEffect"] = json!({"target":"effect.lantern.cloud"});
        invalid("effect", &linked);
    }
}

#[test]
fn restorative_casts_require_an_instantaneous_touch_without_concentration() {
    let mut spell = json!({"level":5,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"touch"},"components":{"verbal":true},
        "duration":{"kind":"instantaneous"},"concentration":false,
        "removesItemCurses":{"version":1}
    });
    assert!(validate_data("spell", &spell, "/data").is_empty());
    spell["restoresReduction"] = json!({"version":1});
    assert!(validate_data("spell", &spell, "/data").is_empty());
    spell.as_object_mut().unwrap().remove("removesItemCurses");
    for (field, value) in [
        ("range", json!({"kind":"distance","feet":30})),
        (
            "duration",
            json!({"kind":"timed","amount":1,"unit":"minute"}),
        ),
        ("concentration", json!(true)),
        ("restoresReduction", json!({"version":2})),
    ] {
        let mut invalid_spell = spell.clone();
        invalid_spell[field] = value;
        invalid("spell", &invalid_spell);
    }
}

#[test]
fn replacing_a_summon_requires_one_instantaneous_spell_without_concentration() {
    let spell = json!({
        "level":2,"castingTime":{"amount":1,"unit":"action"},
        "range":{"kind":"distance","feet":30},"components":{"verbal":true},
        "duration":{"kind":"instantaneous"},"concentration":false,
        "summon":{"version":1,"initiative":"withController","rangeFeet":30,
            "maxActive":1,"recast":"replaceActive","persistsBetweenEncounters":true,
            "statBlock":{"packId":"homebrew.lantern-atlas","packVersion":"1.0.0",
                "entryId":"creature.lantern.folded-runner","revision":1}}
    });
    let errors = validate_data("spell", &spell, "/data");
    assert!(errors.is_empty(), "{errors:?}");
    for (field, value) in [
        ("/summon/maxActive", json!(2)),
        ("/summon/recast", json!("restoreIdentity")),
        ("/summon/concentrationEnd", json!("dismiss")),
        ("/summon/durationMinutes", json!(10)),
        ("/summon/itemActivation", json!({"action":"action"})),
        ("/concentration", json!(true)),
        (
            "/castTraits",
            json!({"version":1,"automaticProjectiles":true}),
        ),
        (
            "/duration",
            json!({"kind":"timed","amount":1,"unit":"minute"}),
        ),
    ] {
        let mut bad = spell.clone();
        let (object, key) = field.rsplit_once('/').unwrap();
        bad.pointer_mut(object).unwrap()[key] = value;
        invalid("spell", &bad);
    }
    let mut missing_limit = spell.clone();
    missing_limit["summon"]
        .as_object_mut()
        .unwrap()
        .remove("maxActive");
    invalid("spell", &missing_limit);

    let mut pack: Value = serde_json::from_str(include_str!(
        "../../../../contracts/compendium/domains/summon.fixture.json"
    ))
    .unwrap();
    let entry = &mut pack["entries"][2];
    assert_eq!(entry["id"], "spell.brasswork.pinwheel");
    entry["data"] = spell;
    entry["data"]["summon"]["statBlock"] = json!({
        "packId":"demo.brasswork", "packVersion":"1.0.0",
        "entryId":"creature.brasswork.messenger", "revision":1
    });
    let pack = parse_pack(&pack).expect("importable source-owned replacement policy");
    assert!(validate_relations(&pack, &BTreeMap::new()).is_empty());
}

#[test]
fn creature_action_profiles_validate_recovery_states_and_mythic_references() {
    let mut data = atlas()
        .entries
        .into_iter()
        .find(|e| e.kind == "creature")
        .unwrap()
        .data;
    let block = &mut data["statBlock"];
    block["traits"] = json!([{"name":"Seconda fase","description":"Tratto di prova."}]);
    let action = block["actions"][0].clone();
    block["legendaryActions"] = json!([action]);
    block["mythicActions"] = json!([action]);
    block["actionEconomy"] = json!({"version":1,
    "recharge":[{"id":"echo","section":"actions","index":0,"maximum":3,"recovery":"longRest","requiresState":"sheltered"}],
    "states":[{"id":"sheltered","label":"Al riparo","restrained":true,"resistsAllDamage":true}],
    "phase":{"traitIndex":0,"restoredHp":12,"maximumMinutes":60,"recovery":"shortOrLongRest","recharge":["echo"]},
    "legendary":{"maximum":3,"actions":[
        {"id":"step","index":0,"cost":1,"enterState":"sheltered","nextChoices":["sweep"]},
        {"id":"sweep","index":0,"section":"mythicActions","cost":2,"leaveState":"sheltered","healingRoll":{"count":2,"sides":8}}
    ]}});
    let errors = validate_data("creature", &data, "/data");
    assert!(errors.is_empty(), "{errors:?}");
    for (field, value) in [
        ("/recharge/0/requiresState", json!("absent")),
        ("/phase/traitIndex", json!(4)),
        ("/phase/recharge/0", json!("absent")),
        ("/legendary/actions/0/nextChoices/0", json!("step")),
        ("/legendary/actions/1/section", json!("legendaryActions")),
    ] {
        let mut bad = data.clone();
        *bad["statBlock"]["actionEconomy"]
            .pointer_mut(field)
            .unwrap() = value;
        invalid("creature", &bad);
    }
    let mut bad = data.clone();
    bad["statBlock"]["actionEconomy"]["recharge"][0]["minimum"] = json!(5);
    invalid("creature", &bad);
    data["statBlock"]["actionEconomy"]
        .as_object_mut()
        .unwrap()
        .remove("phase");
    invalid("creature", &data);
}

#[test]
fn survivor_advancement_requires_the_printed_base_statistics() {
    let source = serde_json::from_str(include_str!(
        "../../../../contracts/compendium/domains/survivor-advancement.fixture.json"
    ))
    .unwrap();
    let pack = parse_pack(&source).expect("installable survivor advancement fixture");
    let printed = &find(&pack, "creature.waystation.lantern-keeper").data;
    for field in ["hitPoints", "hitDice", "abilities"] {
        let mut incomplete = printed.clone();
        incomplete["statBlock"]
            .as_object_mut()
            .unwrap()
            .remove(field);
        invalid("creature", &incomplete);
    }
    let mut invalid_declaration = printed.clone();
    invalid_declaration["statBlock"]["survivorAdvancement"]["version"] = json!(2);
    invalid("creature", &invalid_declaration);
}

#[test]
fn survivor_proficiency_talents_require_the_advancement_profile_and_printed_bonus() {
    let source = serde_json::from_str(include_str!(
        "../../../../contracts/compendium/domains/survivor-advancement.fixture.json"
    ))
    .unwrap();
    let pack = parse_pack(&source).expect("installable survivor talents fixture");
    let printed = &find(&pack, "creature.waystation.lantern-keeper").data;
    let mut unqualified = printed.clone();
    unqualified["statBlock"]
        .as_object_mut()
        .unwrap()
        .remove("survivorAdvancement");
    invalid("creature", &unqualified);
    for (field, value) in [
        ("version", json!(2)),
        ("proficiencyBonus", json!(7)),
        ("alternatives", json!({})),
        (
            "alternatives",
            json!({"Uppercase":{"label":"A","kind":"skill","count":1}}),
        ),
        (
            "alternatives",
            json!({"save":{"label":"A","kind":"savingThrow","count":7}}),
        ),
        (
            "alternatives",
            json!({"skill":{"label":"A","kind":"skill","count":19}}),
        ),
        (
            "alternatives",
            json!({"magic":{"label":"A","kind":"spell","count":1}}),
        ),
    ] {
        let mut bad = printed.clone();
        bad["statBlock"]["survivorProficiencyTalents"][field] = value;
        invalid("creature", &bad);
    }
}
