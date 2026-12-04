use grimoria_compendium::hit_points::{
    Action, DamageBasis, DamagePart, HitPoints, Mode,
    life::{Error, Life, State},
    resolve,
};

#[test]
fn the_natural_die_and_modified_total_are_independent() {
    let life = Life::default();
    let (success, recovery) = life.record(18, 20).unwrap();
    assert_eq!((success.successes, recovery), (1, false));
    let (failure, recovery) = life.record(1, 21).unwrap();
    assert_eq!((failure.failures, recovery), (2, false));
    let (healthy, recovery) = failure.record(20, 24).unwrap();
    assert_eq!(
        healthy,
        Life {
            state: State::Healthy,
            successes: 0,
            failures: 0
        }
    );
    assert!(recovery);
    assert_eq!(life.record(0, 20), Err(Error::InvalidNaturalRoll));
    assert_eq!(life.record(21, 21), Err(Error::InvalidNaturalRoll));
}

#[test]
fn stabilization_and_recovery_clear_both_counters() {
    let life = Life::default().correct(2, 1, false).unwrap();
    let (stable, _) = life.record(8, 10).unwrap();
    assert_eq!(
        stable,
        Life {
            state: State::Stable,
            successes: 0,
            failures: 0
        }
    );
    assert_eq!(stable.record(13, 13), Err(Error::DeathSaveUnavailable));
    let damage = damage(0, 0, 2);
    assert_eq!(stable.after_hit_points(&damage, false).failures, 1);

    let heal = resolve(
        damage.after,
        &Action::Heal { amount: 1 },
        Mode::Automatic,
        &[],
    )
    .unwrap();
    assert_eq!(
        life.after_hit_points(&heal, false),
        Life {
            state: State::Healthy,
            successes: 0,
            failures: 0
        },
    );
}

#[test]
fn damage_at_zero_and_massive_damage_never_archive_automatically() {
    let dying = Life::default();
    let temporary_buffer = damage(0, 5, 3);
    assert_eq!(temporary_buffer.excess_damage, 0);
    assert_eq!(dying.after_hit_points(&temporary_buffer, true).failures, 2);
    assert_eq!(dying.after_hit_points(&damage(0, 0, 0), true), dying);
    let at_zero = dying.after_hit_points(&damage(0, 2, 14), false);
    assert_eq!(at_zero.state, State::Pending);
    let healthy = Life::from_status(damage(8, 2, 22).before, "alive", false, 0, 0);
    assert_eq!(
        healthy.after_hit_points(&damage(8, 2, 21), true).state,
        State::Dying
    );
    assert_eq!(
        healthy.after_hit_points(&damage(8, 2, 22), false).state,
        State::Pending
    );
    assert_eq!(
        dying
            .correct(1, 2, false)
            .unwrap()
            .record(1, 22)
            .unwrap()
            .0
            .failures,
        3,
    );
}

fn damage(
    current: u32,
    temporary: u32,
    amount: u32,
) -> grimoria_compendium::hit_points::Resolution {
    resolve(
        HitPoints {
            current,
            maximum: 12,
            temporary,
        },
        &Action::Damage {
            basis: DamageBasis::Final,
            parts: vec![DamagePart {
                amount,
                damage_type: None,
            }],
        },
        Mode::Manual,
        &[],
    )
    .unwrap()
}
