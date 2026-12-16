use super::{
    super::{WILD_RESURGENCE, active_capability, entry_reference, visible_pools},
    LEGACY_KI, LEGACY_KI_POINTS, LEGACY_SORCEROUS_RESTORATION, LEGACY_SORCERY_POINTS, RestKind,
    SheetReference,
};
use crate::platform::game::runtime::{
    LockedSheet, PrivateState, resource_conversions,
    rest_rules::{Resolution, RestEdition, begin, resolve},
};
use serde_json::{Value, json};
use uuid::Uuid;

fn reference(pack: &str, entry: &str, revision: i32) -> SheetReference {
    SheetReference {
        pack_id: pack.into(),
        pack_version: "1.3.0".into(),
        entry_id: entry.into(),
        release_id: Uuid::nil(),
        revision,
        name: entry.into(),
        source_name: String::new(),
        kind: entry.split('.').next().unwrap().into(),
        proficiency_category: None,
        equipment_data: None,
        spell_level: None,
        casting_ability: None,
        casting_pact: false,
        species_movement: None,
        species_sizes: None,
        class_saves: None,
        unattuned_item_charges: None,
        resource_full_recovery: None,
    }
}

fn state(resource: &SheetReference, current: u64, maximum: u64) -> Value {
    json!({
        "resources": [{
            "id": Uuid::nil(), "kind": "custom", "key": resource.entry_id,
            "reference": entry_reference(resource), "current": current, "maximum": maximum,
        }]
    })
}

fn acquired_feature(feature: &SheetReference, level: u8) -> Value {
    json!({
        "level": level,
        "benefit": {"kind": "entry", "entry": entry_reference(feature), "quantity": 1}
    })
}

#[test]
fn each_revised_psionic_subclass_recovers_one_die_on_short_rest() {
    for entry in [
        "resource.phb-2024.fighter-psi-warrior-number-1-2",
        "resource.phb-2024.rogue-soulknife-number-1-2",
    ] {
        let pins = [reference("official.phb-2024", entry, 1)];
        let pools = visible_pools(&state(&pins[0], 0, 4), &json!({}), &pins);
        assert_eq!(pools[0].rest_recovery(RestKind::Short), 1, "{entry}");
        assert_eq!(pools[0].rest_recovery(RestKind::Long), 4, "{entry}");
        let pools = visible_pools(&state(&pins[0], 4, 4), &json!({}), &pins);
        assert_eq!(pools[0].rest_recovery(RestKind::Short), 0, "{entry}");
    }
}

#[test]
fn legacy_sorcerous_restoration_refreshes_up_to_four_points_only_when_acquired_and_visible() {
    let pins = [
        reference("official.phb-2014", LEGACY_SORCERY_POINTS, 1),
        reference("official.phb-2014", LEGACY_SORCEROUS_RESTORATION, 3),
    ];
    let report = json!({"grants": [acquired_feature(&pins[1], 20)]});
    for (current, expected) in [(0, 4), (18, 2), (20, 0)] {
        let pools = visible_pools(&state(&pins[0], current, 20), &report, &pins);
        assert_eq!(pools[0].rest_recovery(RestKind::Short), expected);
        assert_eq!(pools[0].rest_recovery(RestKind::Long), 20 - current);
    }
    let sheet_state = state(&pins[0], 7, 20);
    let pinned_only = visible_pools(&sheet_state, &json!({}), &pins);
    assert_eq!(pinned_only[0].rest_recovery(RestKind::Short), 0);
    let no_longer_visible = visible_pools(&sheet_state, &report, &pins[..1]);
    assert_eq!(no_longer_visible[0].rest_recovery(RestKind::Short), 0);
}

#[test]
fn bardic_inspiration_requires_the_acquired_font_for_short_rests_in_each_edition() {
    for (pack, inspiration, font, wave_11_revision, wave_12_revision) in [
        (
            "official.phb-2014",
            "feature.phb-2014.classfeature-bard-phb-1-bardic-inspiration",
            "feature.phb-2014.classfeature-bard-phb-5-font-of-inspiration",
            13,
            13,
        ),
        (
            "official.phb-2024",
            "feature.phb-2024.classfeature-bard-xphb-1-bardic-inspiration",
            "feature.phb-2024.classfeature-bard-xphb-5-font-of-inspiration",
            15,
            16,
        ),
    ] {
        for (version, revision) in [
            ("1.3.0", 3),
            ("1.6.0-alpha.11.consolidated.1", wave_11_revision),
            ("1.6.0-alpha.12.consolidated.1", wave_12_revision),
        ] {
            let pins = [inspiration, font].map(|entry| SheetReference {
                pack_version: version.into(),
                ..reference(pack, entry, revision)
            });
            let sheet = state(&pins[0], 1, 4);
            let base = acquired_feature(&pins[0], 1);
            let report = json!({"grants": [base]});
            let pools = visible_pools(&sheet, &report, &pins);
            assert_eq!(pools[0].rest_recovery(RestKind::Long), 3);
            assert_eq!(pools[0].rest_recovery(RestKind::Short), 0);

            let report = json!({"grants": [base, acquired_feature(&pins[1], 5)]});
            let pools = visible_pools(&sheet, &report, &pins);
            assert_eq!(pools[0].rest_recovery(RestKind::Long), 3);
            assert_eq!(pools[0].rest_recovery(RestKind::Short), 3);
            let pools = visible_pools(&sheet, &report, &pins[..1]);
            assert_eq!(pools[0].rest_recovery(RestKind::Short), 0);
        }
    }
}

#[test]
fn wave_11_wild_resurgence_requires_the_exact_acquired_feature() {
    let pins = [SheetReference {
        pack_version: "1.6.0-alpha.11.consolidated.1".into(),
        ..reference("official.phb-2024", WILD_RESURGENCE, 15)
    }];
    let mut grant = acquired_feature(&pins[0], 5);
    let report = json!({"grants": [grant]});
    assert!(active_capability(&report, &pins, WILD_RESURGENCE).is_some());
    assert!(active_capability(&json!({}), &pins, WILD_RESURGENCE).is_none());
    grant["benefit"]["entry"]["revision"] = json!(14);
    let stale = json!({"grants": [grant]});
    assert!(active_capability(&stale, &pins, WILD_RESURGENCE).is_none());
}

#[test]
fn legacy_ki_waits_for_meditation_after_either_rest() {
    let pins = [
        reference("official.phb-2014", LEGACY_KI_POINTS, 1),
        reference("official.phb-2014", LEGACY_KI, 3),
    ];
    let sheet = || {
        let mut state = state(&pins[0], 1, 5);
        state["level"] = json!(5);
        state["hitPoints"] = json!({"current":20,"maximum":20,"temporary":0});
        LockedSheet {
            character_id: Uuid::nil(),
            account_id: Uuid::nil(),
            active: true,
            mode: "guided".into(),
            revision: 1,
            build: json!({}),
            state,
            report: json!({"grants": [acquired_feature(&pins[1], 2)]}),
        }
    };
    for kind in [RestKind::Short, RestKind::Long] {
        for confirmed in [false, true] {
            let mut sheet = sheet();
            let mut private = PrivateState::default();
            let result = begin(kind, RestEdition::Legacy, &mut sheet, &mut private, &pins).unwrap();
            assert_eq!(sheet.state["resources"][0]["current"], 1);
            assert_eq!(result.pending.len(), 1);
            let choice = &result.pending[0];
            assert_eq!(serde_json::to_value(choice).unwrap()["amount"], 4);
            assert!(choice.blocks_next_rest());
            let resolution = if confirmed {
                serde_json::from_value(json!({"kind": "meditateForKi"})).unwrap()
            } else {
                Resolution::Skip
            };
            resolve(
                kind,
                RestEdition::Legacy,
                &mut sheet,
                &mut private,
                &pins,
                choice,
                resolution,
                crate::platform::combat::OwnTurn::Physical,
                &resource_conversions::Rules::default(),
            )
            .unwrap();
            assert_eq!(
                sheet.state["resources"][0]["current"],
                if confirmed { 5 } else { 1 }
            );
        }
    }
}
