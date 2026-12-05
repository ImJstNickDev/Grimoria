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
        id: Uuid::new_v4(),
        canonical: true,
        definition: json!({"mechanics":{"kind":"shield","data":{"armorBonus":3}}}),
        equipped: true,
        attuned: false,
        visible: true,
        visible_reference: false,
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
