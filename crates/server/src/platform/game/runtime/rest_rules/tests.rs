use super::*;

fn sheet(state: Value) -> LockedSheet {
    LockedSheet {
        character_id: Uuid::nil(),
        account_id: Uuid::nil(),
        active: true,
        mode: "transcription".into(),
        revision: 1,
        build: json!({}),
        state,
        report: json!({}),
    }
}

#[test]
fn short_rest_refreshes_pact_separately_and_validates_typed_dice_atomically() {
    let d6 = Uuid::new_v4();
    let d10 = Uuid::new_v4();
    let mut sheet = sheet(json!({
        "level": 4, "hitPoints": {"current": 3, "maximum": 16, "temporary": 2},
        "abilityScores":{"strength": 10, "dexterity": 10, "constitution": 6,
                         "intelligence": 10, "wisdom": 10, "charisma": 10},
        "resources":[
            {"id":d6,"key":"hit-dice.d6","kind":"hitDie","current":1,"maximum":1},
            {"id":d10,"key":"hit-dice.d10","kind":"hitDie","current":1,"maximum":2},
            {"id":Uuid::new_v4(),"kind":"spellSlot","slotLevel":1,"current":0,"maximum":2},
            {"id":Uuid::new_v4(),"kind":"pactSlot","slotLevel":1,"current":0,"maximum":2},
        ]
    }));
    let mut private = PrivateState::default();
    let out = begin(
        RestKind::Short,
        RestEdition::Revised,
        &mut sheet,
        &mut private,
        &[],
    )
    .unwrap();
    assert_eq!(sheet.state["resources"][2]["current"], 0);
    assert_eq!(sheet.state["resources"][3]["current"], 2);
    let choice = &out.pending[0];
    let try_rolls = |sheet: &mut LockedSheet, private: &mut PrivateState, result| {
        resolve(
            RestKind::Short,
            RestEdition::Revised,
            sheet,
            private,
            &[],
            choice,
            Resolution::SpendHitDice {
                rolls: vec![
                    DieRoll {
                        resource_id: d10,
                        result,
                    },
                    DieRoll {
                        resource_id: d6,
                        result: 1,
                    },
                ],
            },
            OwnTurn::Physical,
            &resource_conversions::Rules::default(),
        )
    };
    let original = sheet.state.clone();
    assert!(try_rolls(&mut sheet, &mut private, 11).is_err());
    assert_eq!(sheet.state, original);
    try_rolls(&mut sheet, &mut private, 10).unwrap();
    assert_eq!(
        sheet.state["hitPoints"],
        json!({"current":12,"maximum":16,"temporary":2})
    );
    assert_eq!(sheet.state["resources"][0]["current"], 0);
    assert_eq!(sheet.state["resources"][1]["current"], 0);
}

#[test]
fn legacy_long_rest_uses_shared_multiclass_allowance_and_requires_allocation() {
    let d6 = Uuid::new_v4();
    let d10 = Uuid::new_v4();
    let mut sheet = sheet(json!({
        "level": 5, "hitPoints":{"current":4,"maximum":20,"temporary":3},
        "resources":[
            {"id":d6,"key":"hit-dice.d6","kind":"hitDie","current":0,"maximum":3},
            {"id":d10,"key":"hit-dice.d10","kind":"hitDie","current":0,"maximum":2},
        ]
    }));
    let mut private = PrivateState::default();
    let out = begin(
        RestKind::Long,
        RestEdition::Legacy,
        &mut sheet,
        &mut private,
        &[],
    )
    .unwrap();
    assert_eq!(
        sheet.state["hitPoints"],
        json!({"current":20,"maximum":20,"temporary":0})
    );
    assert!(matches!(
        out.pending[0],
        Choice::RecoverHitDice { limit: 2, .. }
    ));
    resolve(
        RestKind::Long,
        RestEdition::Legacy,
        &mut sheet,
        &mut private,
        &[],
        &out.pending[0],
        Resolution::RecoverHitDice {
            allocations: vec![
                DieAllocation {
                    resource_id: d6,
                    amount: 1,
                },
                DieAllocation {
                    resource_id: d10,
                    amount: 1,
                },
            ],
        },
        OwnTurn::Physical,
        &resource_conversions::Rules::default(),
    )
    .unwrap();
    assert_eq!(sheet.state["resources"][0]["current"], 1);
    assert_eq!(sheet.state["resources"][1]["current"], 1);
}

#[test]
fn long_rest_keeps_unspent_created_slots_without_restoring_spent_extra_capacity() {
    let slot = Uuid::new_v4();
    let mut sheet = sheet(json!({
        "level":5, "hitPoints":{"current":24,"maximum":24},
        "resources":[{"id":slot,"kind":"spellSlot","slotLevel":1,"current":2,"maximum":5,
                      "extraCapacity":2,"extraUnspent":1}]
    }));
    let mut private = PrivateState {
        wild_shape_to_slot_used: true,
        ..Default::default()
    };
    let out = begin(
        RestKind::Long,
        RestEdition::Revised,
        &mut sheet,
        &mut private,
        &[],
    )
    .unwrap();
    let balance = &sheet.state["resources"][0];
    assert_eq!(balance["current"], 4);
    assert_eq!(balance["maximum"], 4);
    assert_eq!(balance["extraUnspent"], 1);
    assert_eq!(balance["extraCapacity"], 1);
    assert!(!private.wild_shape_to_slot_used);
    assert!(out.pending.is_empty());
}
