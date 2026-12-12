use serde_json::json;
use uuid::Uuid;

use super::*;

#[test]
fn current_charges_from_the_old_sheet_take_precedence_over_the_catalog_capacity() {
    let item = Uuid::new_v4();
    let state = json!({"resources":[{"itemChargeFor":item,"current":1,"maximum":3}]});
    let definition = json!({"mechanics":{"kind":"magic-item","data":{"charges":{
        "maximum":7,"recharge":"dawn"
    }}}});
    assert_eq!(
        seed_runtime(&definition, &state, Some(item), true).unwrap(),
        json!({
            "equipped":true,"attuned":false,"charges":{"current":1,"maximum":3}
        })
    );
}

#[test]
fn finished_physical_healing_roll_must_be_within_the_pinned_dice_formula() {
    let reference = json!({"packId":"official.dmg","packVersion":"1.3.0","revision":3,
        "entryId":"magic-item.dmg.potion-of-healing"});
    let item = json!({"reference":reference});
    let healing = healing_formula(&item).unwrap();
    assert_eq!((healing.count, healing.sides, healing.bonus), (2, 4, 2));
    assert!(healing.validate(3).is_err());
    assert_eq!(healing.validate(4).unwrap(), 4);
    assert_eq!(healing.validate(10).unwrap(), 10);
    assert!(healing.validate(11).is_err());
}

#[test]
fn artificer_attunement_capacity_uses_qualified_acquired_revisions() {
    let source = |pack: &str, entry: &str, revision| {
        json!({"benefit":{"kind":"entry","entry":{
            "packId":pack,"packVersion":"1.3.0","revision":revision,"entryId":entry
        }}})
    };
    let adept = source(
        "official.forge-of-the-artificer",
        "feature.forge-of-the-artificer.classfeature-artificer-efa-10-magic-item-adept",
        3,
    );
    let savant = source(
        "official.tasha",
        "feature.tasha.classfeature-artificer-tce-14-magic-item-savant",
        3,
    );
    let master = source(
        "official.tasha",
        "feature.tasha.classfeature-artificer-tce-18-magic-item-master",
        3,
    );
    let unqualified = source(
        "official.tasha",
        "feature.tasha.classfeature-artificer-tce-18-magic-item-master",
        4,
    );
    assert_eq!(
        attunement::capacity(&json!({"grants":[unqualified]})).maximum,
        3
    );
    assert_eq!(attunement::capacity(&json!({"grants":[adept]})).maximum, 4);
    assert_eq!(
        attunement::capacity(&json!({"grants":[savant.clone()]})).maximum,
        5
    );
    let qualified = attunement::capacity(&json!({"grants":[savant, master]}));
    assert_eq!(qualified.maximum, 6);
    assert!(qualified.savant);
    let requirement = |text| json!({"mechanics":{"data":{"attunementRequirement":text}}});
    assert!(attunement::ignores_requirement(
        &requirement("by a spellcaster"),
        &qualified
    ));
    assert!(!attunement::ignores_requirement(
        &requirement("by a creature of evil alignment"),
        &qualified
    ));
}

#[test]
fn official_shield_training_is_optional_when_the_sheet_lacks_qualified_records() {
    let build = json!({"classes":[{"packId":"official.phb-2024","packVersion":"1.3.0","revision":3,"entryId":"class.phb-2024.fighter"}]});
    let shield = json!({"mechanics":{"kind":"shield","data":{"armorBonus":2}}});
    let trained = json!({"stats":{"proficiencies":[{"entry":{"entryId":"shield.phb-2024.shield","packId":"official.phb-2024","packVersion":"1.3.0","revision":1}}]}});
    assert_eq!(
        mechanics::armor_training(&shield, &trained, &build),
        Some(true)
    );
    assert_eq!(
        mechanics::armor_training(&shield, &json!({"stats":{"proficiencies":[]}}), &build),
        Some(false)
    );
    assert_eq!(mechanics::armor_training(&shield, &json!({}), &build), None);
}

#[test]
fn guided_wave_11_training_uses_the_acquired_grant_and_exact_class_revision() {
    let version = "1.6.0-alpha.11.consolidated.1";
    let shield =
        json!({"mechanics":{"kind":"magic-item","baseKind":"shield","baseData":{"armorBonus":2}}});
    let class = |name: &str, pack: &str, revision: i32| json!({"classes":[{"packId":pack,"packVersion":version,"revision":revision,"entryId":name}]});
    let grant = |pack: &str| {
        json!({"stats":{"proficiencies":[{"entry":{"packId":pack,"packVersion":version,
            "revision":1,"entryId":"shield.phb-2024.shield"}}]}})
    };
    let wizard = class("class.phb-2024.wizard", "official.phb-2024", 16);
    let fighter = class("class.phb-2024.fighter", "official.phb-2024", 16);
    let empty = json!({"stats":{"proficiencies":[]}});
    assert_eq!(
        mechanics::armor_training(&shield, &empty, &wizard),
        Some(false)
    );
    assert_eq!(
        mechanics::armor_training(&shield, &grant("official.phb-2024"), &fighter),
        Some(true)
    );
    assert_eq!(
        mechanics::armor_training(&shield, &grant("homebrew.demo"), &wizard),
        Some(false)
    );
    assert_eq!(
        mechanics::armor_training(&shield, &json!({}), &wizard),
        None
    );
    assert_eq!(
        mechanics::armor_training(
            &shield,
            &empty,
            &class("class.phb-2024.wizard", "official.phb-2024", 17)
        ),
        None
    );
    assert_eq!(
        mechanics::armor_training(
            &shield,
            &empty,
            &class("class.phb-2024.wizard", "homebrew.demo", 16)
        ),
        None
    );
}

#[test]
fn declarative_training_attests_the_exact_primary_and_preserves_unknown() {
    use grimoria_compendium::{
        builder::{DerivedValue, RuntimeStatistics},
        rules::AttackMode,
    };
    let primary = json!({"packId":"homebrew.mist","packVersion":"2.5.0","revision":42,"entryId":"class.mist.navigator"});
    let build = json!({"classes":[primary]});
    let shield = json!({
        "reference":{"packId":"official.dmg","packVersion":"1.5.0","entryId":"magic-item.dmg.arrow-catching-shield","revision":5},
        "mechanics":{"kind":"magic-item","baseKind":"shield","baseData":{"armorBonus":2},
            "data":{"attunement":true,"modifiers":[{"stat":"armorClass","operation":"add","value":2}]}}
    });
    let body = json!({"mechanics":{"kind":"armor","data":{"category":"medium","armorClass":13}}});
    let mut report = json!({"armorTraining":{"source":primary,"status":"qualified","policy":"revised","proficiencies":{
        "light":{"entry":{"packId":"homebrew.mist","packVersion":"2.5.0","revision":2,"entryId":"proficiency.mist.cloth"},"trained":false},
        "medium":{"entry":{"packId":"homebrew.mist","packVersion":"2.5.0","revision":3,"entryId":"proficiency.mist.hide"},"trained":true},
        "heavy":{"entry":{"packId":"homebrew.mist","packVersion":"2.5.0","revision":4,"entryId":"proficiency.mist.steel"},"trained":false},
        "shield":{"entry":{"packId":"homebrew.mist","packVersion":"2.5.0","revision":5,"entryId":"shield.mist.ward"},"trained":false}
    }}});
    assert_eq!(
        mechanics::armor_training(&shield, &report, &build),
        Some(false)
    );
    assert_eq!(
        mechanics::armor_training(&body, &report, &build),
        Some(true)
    );
    for (trained, ordinary, ranged) in [(false, 11.0, None), (true, 13.0, Some(2))] {
        report["armorTraining"]["proficiencies"]["shield"]["trained"] = json!(trained);
        assert_eq!(
            mechanics::armor_training(&shield, &report, &build),
            Some(trained)
        );
        let gear = [worn(shield.clone(), true)];
        let mut stats = RuntimeStatistics::default();
        stats.values.insert(
            "ability.dex.modifier".to_owned(),
            DerivedValue {
                base: 1.0,
                value: 1.0,
                unit: None,
                contributions: Vec::new(),
                override_value: None,
            },
        );
        mechanics::apply_statistics(&mut stats, &gear, Some(&report), &build, &Value::Null, &[]);
        assert_eq!(stats.values["armor.class"].value, ordinary);
        assert_eq!(
            mechanics::apply_attack_defense(
                &mut stats,
                &gear,
                AttackMode::Ranged,
                Some(true),
                Some(&report),
                &build,
                &Value::Null,
            ),
            ranged
        );
        assert_eq!(
            stats.values["armor.class"].value,
            ordinary + f64::from(ranged.unwrap_or(0))
        );
    }
    report["armorTraining"]["source"]["revision"] = json!(41);
    assert_eq!(mechanics::armor_training(&shield, &report, &build), None);

    let old = json!({"packId":"official.phb-2024","packVersion":"1.3.0","revision":3,"entryId":"class.phb-2024.fighter"});
    let old_build = json!({"classes":[old]});
    let mut historical = json!({"stats":{"proficiencies":[]}});
    assert_eq!(
        mechanics::armor_training(&shield, &historical, &old_build),
        Some(false)
    );
    historical["armorTraining"] = json!({"source":old,"status":"unknown"});
    assert_eq!(
        mechanics::armor_training(&shield, &historical, &old_build),
        None
    );
    historical["armorTraining"] = json!(null);
    assert_eq!(
        mechanics::armor_training(&shield, &historical, &old_build),
        None
    );
}

#[test]
fn cast_instrument_and_granted_item_can_be_equipped_without_stat_modifiers() {
    for data in [
        json!({"semanticTags":["grimoria:focus/holy"]}),
        json!({"itemCasting":[{"requiresEquipped":true}]}),
    ] {
        assert!(mechanics::can_equip(
            &json!({"mechanics":{"kind":"equipment","data":data}})
        ));
    }
    assert!(!mechanics::can_equip(
        &json!({"mechanics":{"kind":"equipment","data":{"semanticTags":["homebrew:misc"]}}})
    ));
}

#[test]
fn alternate_armor_chooses_one_formula_and_preserves_a_shield_and_override() {
    use grimoria_compendium::builder::{DerivedValue, RuntimeStatistics};
    let value = |value| DerivedValue {
        base: value,
        value,
        unit: None,
        contributions: Vec::new(),
        override_value: None,
    };
    let id = Uuid::new_v4();
    let state = json!({"effects":[{"id":id,"reference":{"packId":"fixture.arcana","packVersion":"1.0.0","entryId":"spell.fixture.first","revision":1},
        "operational":true,"lifecycle":{"version":1,"armorClass":{"base":13,"ability":"dex","requiresUnarmored":true}}},
        {"id":Uuid::new_v4(),"reference":{"packId":"fixture.arcana","packVersion":"1.0.0","entryId":"spell.fixture.second","revision":1},
        "operational":true,"lifecycle":{"version":1,"armorClass":{"base":12,"ability":"dex","requiresUnarmored":true}}}]});
    let shield = CombatItem {
        magically_suppressed: false,
        id: Uuid::new_v4(),
        canonical: true,
        definition: json!({"mechanics":{"kind":"shield","data":{"armorBonus":3}}}),
        equipped: true,
        attuned: false,
        visible: true,
        visible_reference: false,
        allocation: None,
        name: "Scudo sintetico".into(),
    };
    let mut stats = RuntimeStatistics::default();
    stats
        .values
        .insert("ability.dex.modifier".into(), value(2.0));
    for (correction, expected) in [(None, 18.0), (Some(20.0), 20.0)] {
        let mut ac = value(12.0);
        ac.override_value = correction;
        stats.values.insert("armor.class".into(), ac);
        mechanics::apply_statistics(
            &mut stats,
            std::slice::from_ref(&shield),
            None,
            &json!({}),
            &state,
            &[],
        );
        assert_eq!(stats.values["armor.class"].value, expected);
    }
}

fn worn(definition: serde_json::Value, attuned: bool) -> CombatItem {
    CombatItem {
        magically_suppressed: false,
        id: Uuid::new_v4(),
        canonical: true,
        definition,
        equipped: true,
        attuned,
        visible: true,
        visible_reference: false,
        allocation: None,
        name: "Oggetto di prova".into(),
    }
}

#[test]
fn conditional_ac_preserves_the_shield_and_requires_bracers_worn_and_attuned() {
    use grimoria_compendium::builder::{DerivedValue, RuntimeStatistics};
    let stats_with = |items: &[CombatItem]| {
        let mut stats = RuntimeStatistics::default();
        stats.values.insert(
            "ability.dex.modifier".into(),
            DerivedValue {
                base: 2.0,
                value: 2.0,
                unit: None,
                contributions: Vec::new(),
                override_value: None,
            },
        );
        mechanics::apply_statistics(&mut stats, items, None, &json!({}), &json!({}), &[]);
        stats.values["armor.class"].value
    };
    let brace = json!({
        "reference":{"packId":"official.dmg","packVersion":"1.5.0","entryId":"magic-item.dmg.bracers-of-defense","revision":5},
        "mechanics":{"kind":"magic-item","data":{"attunement":true,"modifiers":[{"stat":"armorClass","operation":"add","value":2}]}}
    });
    assert_eq!(stats_with(&[worn(brace.clone(), true)]), 14.0);
    assert_eq!(
        stats_with(&[worn(brace.clone(), true), worn(brace.clone(), true)]),
        14.0
    );
    assert_eq!(stats_with(&[worn(brace.clone(), false)]), 12.0);
    let mut unworn = worn(brace.clone(), true);
    unworn.equipped = false;
    assert_eq!(stats_with(&[unworn]), 12.0);
    let shield = worn(
        json!({
            "reference":{"packId":"official.dmg","packVersion":"1.4.0","entryId":"magic-item.dmg.arrow-catching-shield","revision":4},
            "mechanics":{"kind":"magic-item","baseKind":"shield","baseData":{"armorBonus":2},
                "data":{"attunement":true,"modifiers":[{"stat":"armorClass","operation":"add","value":2}]}}
        }),
        true,
    );
    assert_eq!(stats_with(&[worn(brace.clone(), true), shield]), 14.0);
    let armor = worn(
        json!({"mechanics":{"kind":"armor","data":{"armorClass":16,"category":"heavy"}}}),
        false,
    );
    assert_eq!(stats_with(&[worn(brace, true), armor]), 16.0);
}

#[test]
fn ranged_shield_armor_class_respects_qualified_training() {
    use grimoria_compendium::{
        builder::{DerivedValue, RuntimeStatistics},
        rules::AttackMode,
    };

    let shield = worn(
        json!({
            "reference":{"packId":"official.dmg","packVersion":"1.5.0","entryId":"magic-item.dmg.arrow-catching-shield","revision":5},
            "mechanics":{"kind":"magic-item","baseKind":"shield","baseData":{"armorBonus":2},
                "data":{"attunement":true,"modifiers":[{"stat":"armorClass","operation":"add","value":2}]}}
        }),
        true,
    );
    let build = json!({"classes":[{"packId":"official.phb-2024","packVersion":"1.3.0","revision":3,"entryId":"class.phb-2024.fighter"}]});
    let trained = json!({"stats":{"proficiencies":[{"entry":{"entryId":"shield.phb-2024.shield","packId":"official.phb-2024","packVersion":"1.3.0","revision":1}}]}});
    let untrained = json!({"stats":{"proficiencies":[]}});
    for (report, bonus) in [
        (Some(&trained), Some(2)),
        (Some(&untrained), None),
        (None, Some(2)),
    ] {
        let mut stats = RuntimeStatistics::default();
        stats.values.insert(
            "armor.class".into(),
            DerivedValue {
                base: 12.0,
                value: 12.0,
                unit: None,
                contributions: Vec::new(),
                override_value: None,
            },
        );
        assert_eq!(
            mechanics::apply_attack_defense(
                &mut stats,
                std::slice::from_ref(&shield),
                AttackMode::Ranged,
                Some(true),
                report,
                &build,
                &json!({}),
            ),
            bonus
        );
        assert_eq!(
            stats.values["armor.class"].value,
            12.0 + f64::from(bonus.unwrap_or(0))
        );
    }
}

#[test]
fn bloodrage_replaces_legacy_addends_only_below_the_qualified_threshold() {
    use grimoria_compendium::{builder::RuntimeStatistics, hit_points::HitPoints};

    let item = json!({
        "reference":{"packId":"official.book-of-many-things","packVersion":"1.5.0",
            "entryId":"magic-item.book-of-many-things.bloodrage-greataxe","revision":1},
        "mechanics":{"kind":"magic-item","baseKind":"weapon","data":{"modifiers":[
            {"stat":"attack","operation":"add","value":2},{"stat":"damage","operation":"add","value":2}
        ]}}
    });
    let held = worn(item.clone(), false);
    for statistic in ["attack", "damage"] {
        assert_eq!(held.weapon_adjustment(statistic), 0);
    }
    let other = worn(json!({"mechanics":{"kind":"weapon","data":{}}}), false);
    let items = [held, other];
    let stats = RuntimeStatistics::default();
    for (points, index, expected) in [
        (Some(6), 0, 0),
        (Some(5), 0, 2),
        (Some(5), 1, 0),
        (None, 0, 0),
    ] {
        let hit_points = points.map(|current| HitPoints {
            current,
            maximum: 11,
            temporary: 20,
        });
        let bonuses =
            mechanics::passive::weapon_bonuses(&items, &items[index], false, hit_points, &stats);
        assert_eq!((bonuses.attack, bonuses.damage), (expected, expected));
    }
    let mut new_revision = item;
    new_revision["reference"]["revision"] = json!(2);
    assert_eq!(worn(new_revision, false).weapon_adjustment("attack"), 2);
}

#[test]
fn equipped_passive_armor_class_uses_the_imported_expression_and_visible_source() {
    use grimoria_compendium::builder::{DerivedValue, RuntimeStatistics};

    let item_data = json!({
        "attunement": true,
        "rules": {
            "version": 1,
            "trigger": "itemPassive",
            "requires": {"op":"all","terms":[
                {"op":"itemState","state":"possessed"},
                {"op":"itemState","state":"equipped"},
                {"op":"itemState","state":"attuned"},
                {"op":"hpThreshold","percent":50,"comparison":"atOrBelow"}
            ]},
            "contributions": [{
                "stat": "armor.class",
                "operation": "add",
                "value": {"op":"maximum","left":{"op":"constant","value":1},
                    "right":{"op":"abilityModifier","ability":"int"}}
            }]
        }
    });
    let archive: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../../../contracts/rules/fixtures/resonance.json"
    ))
    .unwrap();
    let mut catalog = archive;
    catalog["entries"].as_array_mut().unwrap().push(json!({
        "id": "magic-item.testatelier.sigil",
        "kind": "magic-item",
        "source": "testatelier",
        "revision": 1,
        "visibility": "public",
        "translations": {"en":{"name":"Training sigil","description":"Synthetic example."}},
        "data": item_data,
        "relations": []
    }));
    let pack = grimoria_compendium::parse_pack(&catalog).unwrap();
    let entry = pack.entries.last().unwrap();
    let mut item = worn(
        json!({
            "reference":{"packId":pack.manifest.id,"packVersion":pack.manifest.version,
                "entryId":entry.id,"revision":entry.revision},
            "mechanics":{"kind":entry.kind,"data":entry.data}
        }),
        true,
    );
    assert!(mechanics::can_equip(&item.definition));
    for (points, equipped, attuned, visible, override_value, expected) in [
        (Some(10), true, true, true, None, 18.0),
        (Some(10), true, true, false, None, 18.0),
        (Some(10), false, true, true, None, 15.0),
        (Some(10), true, false, true, None, 15.0),
        (Some(11), true, true, true, None, 15.0),
        (None, true, true, true, None, 15.0),
        (Some(10), true, true, true, Some(21.0), 21.0),
    ] {
        item.equipped = equipped;
        item.attuned = attuned;
        item.visible = visible;
        item.visible_reference = visible;
        let mut stats = RuntimeStatistics::default();
        for (key, value, correction) in [
            ("ability.dex.modifier", 2.0, None),
            ("ability.int.modifier", 3.0, None),
            ("armor.class", 12.0, override_value),
        ] {
            stats.values.insert(
                key.into(),
                DerivedValue {
                    base: value,
                    value,
                    unit: None,
                    contributions: Vec::new(),
                    override_value: correction,
                },
            );
        }
        let mut state = json!({"effects":[{"id":Uuid::new_v4(),
            "reference":{"packId":"fixture.arcana","packVersion":"1.0.0","entryId":"spell.fixture.first","revision":1},
            "operational":true,"lifecycle":{"version":1,"armorClass":{"base":13,"ability":"dex","requiresUnarmored":true}}
        }]});
        if let Some(current) = points {
            state["hitPoints"] = json!({"current":current,"maximum":20,"temporary":100});
        }
        mechanics::apply_statistics(
            &mut stats,
            std::slice::from_ref(&item),
            None,
            &json!({}),
            &state,
            &[],
        );
        let ac = &stats.values["armor.class"];
        assert_eq!(ac.value, expected);
        assert_eq!(
            ac.contributions
                .iter()
                .any(|row| row.source == item.reference()),
            visible && equipped && attuned && points == Some(10)
        );
    }
}

#[test]
fn legacy_conditional_addends_never_apply_as_static_equipment_bonuses() {
    let item = worn(
        json!({"mechanics":{"kind":"magic-item","baseKind":"weapon","data":{"modifiers":[
            {"stat":"damage","operation":"add","value":2,"condition":{"kind":"level","minimum":2}},
            {"stat":"damage","operation":"add","value":1}
        ]}}}),
        false,
    );
    assert_eq!(item.weapon_adjustment("damage"), 1);
}

#[test]
fn legacy_archery_training_requires_the_qualified_weapon_and_attunement() {
    use grimoria_compendium::builder::RuntimeStatistics;

    let brace = json!({
        "reference":{"packId":"official.dmg","packVersion":"1.3.0",
            "entryId":"magic-item.dmg.bracers-of-archery","revision":3},
        "mechanics":{"kind":"magic-item","data":{"attunement":true,"modifiers":[
            {"stat":"damage","operation":"add","value":2}
        ]}}
    });
    for (equipped, attuned, legacy_bow, expected) in [
        (true, true, true, (2, true)),
        (true, true, false, (0, false)),
        (true, false, true, (0, false)),
        (false, true, true, (0, false)),
    ] {
        let mut item = worn(brace.clone(), attuned);
        item.equipped = equipped;
        let weapon = worn(json!({"mechanics":{"kind":"weapon","data":{}}}), false);
        let items = [item, weapon];
        let bonuses = mechanics::passive::weapon_bonuses(
            &items,
            &items[1],
            legacy_bow,
            None,
            &RuntimeStatistics::default(),
        );
        assert_eq!((bonuses.damage, bonuses.proficiency), expected);
    }
}

#[test]
fn consultative_groups_neither_equip_nor_acquire_the_nominal_base_kind() {
    for slug in ["defender", "dragon-scale-mail"] {
        let group = json!({
            "reference":{"packId":"official.dmg","packVersion":"1.5.0","entryId":format!("magic-item.dmg.{slug}"),"revision":5},
            "mechanics":{"kind":"magic-item","baseKind":"armor","baseData":{"armorClass":16},
                "data":{"attunement":true,"modifiers":[{"stat":"armorClass","operation":"add","value":1}]}}
        });
        assert_eq!(mechanics::kind(&group), Some("magic-item"));
        assert!(!mechanics::can_equip(&group));
        let rule = crate::platform::equipment_errata::EquipmentRule::for_item(&group).unwrap();
        let mut projected = group["mechanics"].clone();
        rule.project_mechanics(&mut projected);
        assert!(projected["baseData"].is_null());
        assert!(projected["data"]["modifiers"].is_null());
    }
}
