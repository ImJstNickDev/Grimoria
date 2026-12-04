use grimoria_compendium::domain_schema::validate_data;
use serde_json::json;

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
