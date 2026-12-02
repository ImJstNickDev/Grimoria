use grimoria_compendium::hit_points::{
    Action, Applicability, DamageBasis, DamagePart, DamageType, Defense, DefenseKind, Error,
    HitPoints, Mode, TemporaryChoice, resolve,
};

fn hp(current: u32, maximum: u32, temporary: u32) -> HitPoints {
    HitPoints {
        current,
        maximum,
        temporary,
    }
}

fn part(amount: u32, damage_type: Option<DamageType>) -> DamagePart {
    DamagePart {
        amount,
        damage_type,
    }
}

fn defense(kind: DefenseKind, damage_type: Option<DamageType>) -> Defense {
    Defense {
        kind,
        damage_type,
        applicability: Applicability::Applies,
    }
}

fn damage(basis: DamageBasis, parts: Vec<DamagePart>) -> Action {
    Action::Damage { basis, parts }
}

#[test]
fn original_compound_damage_applies_defenses_and_absorption_in_order() {
    let before = hp(10, 20, 3);
    let result = resolve(
        before,
        &damage(
            DamageBasis::Original,
            vec![
                part(5, Some(DamageType::Fire)),
                part(9, Some(DamageType::Cold)),
                part(4, None),
            ],
        ),
        Mode::Automatic,
        &[
            defense(DefenseKind::Vulnerability, Some(DamageType::Fire)),
            defense(DefenseKind::Resistance, Some(DamageType::Fire)),
            defense(DefenseKind::Immunity, Some(DamageType::Cold)),
            defense(DefenseKind::Vulnerability, Some(DamageType::Cold)),
        ],
    )
    .unwrap();
    assert_eq!(result.before, before);
    assert_eq!(result.after, hp(5, 20, 0));
    assert_eq!(result.total_damage, 8);
    assert_eq!(result.absorbed_temporary, 3);
    assert_eq!(result.excess_damage, 0);
    assert_eq!(result.parts[0].original_amount, Some(5));
    assert_eq!(result.parts[0].final_amount, 4);
    assert_eq!(
        result.parts[0].applied_defenses,
        [DefenseKind::Resistance, DefenseKind::Vulnerability]
    );
    assert_eq!(result.parts[1].final_amount, 0);
    assert_eq!(result.parts[1].applied_defenses, [DefenseKind::Immunity]);
    assert_eq!(result.parts[2].damage_type, None);
    assert_eq!(result.parts[2].final_amount, 4);
    assert!(result.parts[2].applied_defenses.is_empty());
}

#[test]
fn matching_defenses_do_not_stack_and_all_damage_matches_generic() {
    let result = resolve(
        hp(20, 20, 0),
        &damage(
            DamageBasis::Original,
            vec![part(5, Some(DamageType::Fire)), part(9, None)],
        ),
        Mode::Automatic,
        &[
            defense(DefenseKind::Resistance, Some(DamageType::Fire)),
            defense(DefenseKind::Resistance, None),
            defense(DefenseKind::Vulnerability, Some(DamageType::Fire)),
            defense(DefenseKind::Vulnerability, Some(DamageType::Fire)),
        ],
    )
    .unwrap();
    assert_eq!(result.parts[0].final_amount, 4);
    assert_eq!(result.parts[1].final_amount, 4);
    assert_eq!(result.after, hp(12, 20, 0));
}

#[test]
fn assisted_and_automatic_modes_compute_the_same_qualified_damage() {
    // The transport owns confirmation. The pure preview and the confirmed
    // calculation must resolve the same deterministic damage.
    let action = damage(DamageBasis::Original, vec![part(9, Some(DamageType::Fire))]);
    let before = hp(10, 20, 3);
    let defenses = [defense(DefenseKind::Resistance, Some(DamageType::Fire))];
    let automatic = resolve(before, &action, Mode::Automatic, &defenses).unwrap();
    let assisted = resolve(before, &action, Mode::Assisted, &defenses).unwrap();
    assert_eq!(automatic, assisted);
    assert_eq!(assisted.after, hp(9, 20, 0));
    assert_eq!(
        resolve(before, &action, Mode::Manual, &defenses),
        Err(Error::OriginalDamageUnavailable)
    );
}

#[test]
fn unknown_defenses_require_a_table_value_only_if_they_can_change_the_result() {
    let action = damage(DamageBasis::Original, vec![part(1, Some(DamageType::Fire))]);
    let before = hp(10, 20, 3);
    let mut unresolved = defense(DefenseKind::Vulnerability, Some(DamageType::Fire));
    unresolved.applicability = Applicability::Unknown;
    assert_eq!(
        resolve(before, &action, Mode::Automatic, &[unresolved]),
        Err(Error::UnresolvedDefense)
    );
    let resisted = resolve(
        before,
        &action,
        Mode::Automatic,
        &[
            unresolved,
            defense(DefenseKind::Resistance, Some(DamageType::Fire)),
        ],
    )
    .unwrap();
    assert_eq!(resisted.after, before);
    assert_eq!(
        resisted.parts[0].applied_defenses,
        [DefenseKind::Resistance]
    );

    let irrelevant = Defense {
        damage_type: Some(DamageType::Cold),
        ..unresolved
    };
    let inactive = Defense {
        applicability: Applicability::DoesNotApply,
        ..unresolved
    };
    assert_eq!(
        resolve(before, &action, Mode::Automatic, &[irrelevant, inactive])
            .unwrap()
            .after,
        hp(10, 20, 2)
    );
}

#[test]
fn final_damage_bypasses_defenses_in_all_modes_but_spends_temporary_points() {
    let before = hp(10, 20, 3);
    let action = damage(DamageBasis::Final, vec![part(5, Some(DamageType::Fire))]);
    let defenses = [defense(DefenseKind::Immunity, Some(DamageType::Fire))];
    for mode in [Mode::Manual, Mode::Assisted, Mode::Automatic] {
        let result = resolve(before, &action, mode, &defenses).unwrap();
        assert_eq!(result.after, hp(8, 20, 0));
        assert_eq!(result.parts[0].original_amount, None);
        assert_eq!(result.parts[0].final_amount, 5);
        assert!(result.parts[0].applied_defenses.is_empty());
    }
    let zero = damage(DamageBasis::Final, vec![part(0, None)]);
    assert_eq!(
        resolve(before, &zero, Mode::Manual, &[]).unwrap().after,
        before
    );
}

#[test]
fn damage_rejects_empty_events_and_duplicate_type_subtotals() {
    let before = hp(5, 10, 0);
    assert_eq!(
        resolve(
            before,
            &damage(DamageBasis::Final, Vec::new()),
            Mode::Automatic,
            &[]
        ),
        Err(Error::EmptyDamage)
    );
    for basis in [DamageBasis::Original, DamageBasis::Final] {
        assert_eq!(
            resolve(
                before,
                &damage(basis, vec![part(1, None), part(3, None)]),
                Mode::Automatic,
                &[]
            ),
            Err(Error::DuplicateDamageType)
        );
    }
}

#[test]
fn large_damage_preserves_totals_and_excess_at_zero() {
    let result = resolve(
        hp(10, 20, 3),
        &damage(
            DamageBasis::Original,
            vec![
                part(u32::MAX, Some(DamageType::Fire)),
                part(9, Some(DamageType::Cold)),
            ],
        ),
        Mode::Automatic,
        &[defense(DefenseKind::Vulnerability, Some(DamageType::Fire))],
    )
    .unwrap();
    assert_eq!(result.after, hp(0, 20, 0));
    assert_eq!(result.total_damage, 8_589_934_599);
    assert_eq!(result.excess_damage, 8_589_934_586);
    let again = resolve(
        result.after,
        &damage(DamageBasis::Final, vec![part(4, None)]),
        Mode::Automatic,
        &[],
    )
    .unwrap();
    assert_eq!(again.after, result.after);
    assert_eq!(again.excess_damage, 4);
}

#[test]
fn healing_caps_current_points_and_does_not_change_temporary_points() {
    assert_eq!(
        resolve(
            hp(10, 20, 3),
            &Action::Heal { amount: u32::MAX },
            Mode::Automatic,
            &[]
        )
        .unwrap()
        .after,
        hp(20, 20, 3)
    );
    assert_eq!(
        resolve(hp(0, 20, 3), &Action::Heal { amount: 2 }, Mode::Manual, &[])
            .unwrap()
            .after,
        hp(2, 20, 3)
    );
}

#[test]
fn temporary_grant_keeps_or_replaces_and_never_heals() {
    for (before, amount, choice, after) in [
        (hp(0, 20, 0), 5, TemporaryChoice::Keep, hp(0, 20, 5)),
        (hp(0, 20, 0), 5, TemporaryChoice::Replace, hp(0, 20, 5)),
        (hp(20, 20, 3), 5, TemporaryChoice::Keep, hp(20, 20, 3)),
        (hp(20, 20, 3), 5, TemporaryChoice::Replace, hp(20, 20, 5)),
        (hp(20, 20, 5), 3, TemporaryChoice::Replace, hp(20, 20, 3)),
    ] {
        let result = resolve(
            before,
            &Action::GrantTemporary { amount, choice },
            Mode::Manual,
            &[],
        )
        .unwrap();
        assert_eq!(result.after, after);
    }
    assert_eq!(
        resolve(
            hp(10, 20, 3),
            &Action::GrantTemporary {
                amount: 0,
                choice: TemporaryChoice::Replace,
            },
            Mode::Manual,
            &[],
        ),
        Err(Error::ZeroTemporaryGrant)
    );
}

#[test]
fn corrections_stay_distinct_from_damage_and_preserve_state_invariants() {
    let before = hp(10, 20, 3);
    let result = resolve(
        before,
        &Action::CorrectCurrent { current: 0 },
        Mode::Manual,
        &[],
    )
    .unwrap();
    assert_eq!(result.after, hp(0, 20, 3));
    assert!(result.parts.is_empty());
    assert_eq!(result.absorbed_temporary, 0);
    assert_eq!(
        resolve(
            before,
            &Action::CorrectCurrent { current: 21 },
            Mode::Manual,
            &[],
        ),
        Err(Error::CurrentAboveMaximum)
    );
    assert_eq!(
        resolve(
            before,
            &Action::CorrectMaximum { maximum: 9 },
            Mode::Manual,
            &[]
        )
        .unwrap()
        .after,
        hp(9, 9, 3)
    );
    assert_eq!(
        resolve(
            before,
            &Action::CorrectMaximum { maximum: 0 },
            Mode::Manual,
            &[]
        ),
        Err(Error::ZeroMaximum)
    );
    assert_eq!(
        resolve(
            before,
            &Action::CorrectTemporary { temporary: 0 },
            Mode::Manual,
            &[]
        )
        .unwrap()
        .after,
        hp(10, 20, 0)
    );
    assert_eq!(
        resolve(
            hp(11, 10, 0),
            &Action::Heal { amount: 1 },
            Mode::Manual,
            &[]
        ),
        Err(Error::InvalidState)
    );
}

#[test]
fn legacy_hit_points_without_temporary_value_can_enter_the_runtime() {
    let legacy: HitPoints = serde_json::from_str(r#"{"current":5,"maximum":9}"#).unwrap();
    let result = resolve(legacy, &Action::Heal { amount: 2 }, Mode::Automatic, &[]).unwrap();
    assert_eq!(result.before, hp(5, 9, 0));
    assert_eq!(result.after, hp(7, 9, 0));
}
