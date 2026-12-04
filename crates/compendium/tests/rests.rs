use grimoria_compendium::{
    hit_points::HitPoints,
    rests::{RestEdition, RestKind, hit_die_healing, long_rest_hit_points},
};

#[test]
fn rest_prerequisites_and_dice_recovery_follow_the_edition() {
    assert!(!RestEdition::Legacy.requires_positive_hp(RestKind::Short));
    assert!(RestEdition::Legacy.requires_positive_hp(RestKind::Long));
    assert!(RestEdition::Revised.requires_positive_hp(RestKind::Short));
    assert!(RestEdition::Revised.requires_positive_hp(RestKind::Long));
    assert_eq!(RestEdition::Legacy.recovered_hit_dice(Some(5), 4), Some(2));
    assert_eq!(RestEdition::Legacy.recovered_hit_dice(Some(1), 1), Some(1));
    assert_eq!(RestEdition::Legacy.recovered_hit_dice(None, 4), None);
    assert_eq!(RestEdition::Revised.recovered_hit_dice(None, 4), Some(4));
}

#[test]
fn physical_hit_die_healing_checks_faces_and_edition_minimum_per_die() {
    assert_eq!(hit_die_healing(RestEdition::Legacy, 6, 1, -3), Some(0));
    assert_eq!(hit_die_healing(RestEdition::Revised, 6, 1, -3), Some(1));
    assert_eq!(hit_die_healing(RestEdition::Revised, 10, 7, 2), Some(9));
    assert_eq!(hit_die_healing(RestEdition::Revised, 8, 9, 0), None);
    assert_eq!(hit_die_healing(RestEdition::Revised, 12, 0, 0), None);
    assert_eq!(hit_die_healing(RestEdition::Revised, 20, 10, 0), None);
}

#[test]
fn long_rest_restores_real_hp_and_ends_temporary_hp() {
    assert_eq!(
        long_rest_hit_points(HitPoints {
            current: 3,
            maximum: 12,
            temporary: 7
        }),
        HitPoints {
            current: 12,
            maximum: 12,
            temporary: 0
        },
    );
}
