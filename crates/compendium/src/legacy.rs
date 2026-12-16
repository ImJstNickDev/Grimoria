//! Revision correspondence for already qualified, specialized 1.3.0 handlers.
//! The private qualification checks the content of each selected source against both archives.
use crate::{Pack, builder::EntryRef};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

const PARITY_CONSOLIDATED_1: &str = "1.6.0-alpha.10.consolidated.1";
const PARITY_WAVE_11_CONSOLIDATED_1: &str = "1.6.0-alpha.11.consolidated.1";
const PARITY_WAVE_12: &str = "1.6.0-alpha.12.consolidated.1";
const PARITY_WAVE_13: &str = "1.6.0-alpha.13.consolidated.1";
const PARITY_WAVE_14: &str = "1.6.0-alpha.14.consolidated.1";

static BUILDER_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1.json"
    ))
    .expect("validated legacy adapter bindings")
});

static MAGIC_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.5.0.json"
    ))
    .expect("validated Magic & Conditions adapter bindings")
});

static PARITY_ALPHA_1_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.1.json"
    ))
    .expect("validated Rules Parity alpha.1 adapter bindings")
});

static PARITY_ALPHA_2_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.2.json"
    ))
    .expect("validated Rules Parity alpha.2 adapter bindings")
});

static PARITY_ALPHA_3_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.3.json"
    ))
    .expect("validated Rules Parity alpha.3 adapter bindings")
});

static PARITY_ALPHA_4_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.4.json"
    ))
    .expect("validated Rules Parity alpha.4 adapter bindings")
});

static PARITY_ALPHA_5_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.5.json"
    ))
    .expect("validated retained Rules Parity alpha.5 adapter bindings")
});

static PARITY_ALPHA_6_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.6.json"
    ))
    .expect("validated Rules Parity alpha.6 adapter bindings")
});

static PARITY_ALPHA_7_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.7.json"
    ))
    .expect("validated Rules Parity alpha.7 adapter bindings")
});

static PARITY_ALPHA_8_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.8.json"
    ))
    .expect("validated Rules Parity alpha.8 adapter bindings")
});

static PARITY_ALPHA_9_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.9.json"
    ))
    .expect("validated Rules Parity alpha.9 adapter bindings")
});

static PARITY_CONSOLIDATED_1_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.10.consolidated.1.json"
    ))
    .expect("validated consolidated Rules Parity adapter bindings")
});

static PARITY_WAVE_11_CONSOLIDATED_1_BINDINGS: LazyLock<Vec<(String, i32, i32)>> =
    LazyLock::new(|| {
        serde_json::from_str(include_str!(
            "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.11.consolidated.1.json"
        ))
        .expect("validated consolidated Rules Parity alpha.11 adapter bindings")
    });

// These class revisions establish the armor training rules only. Their other
// features can have changed independently of the four proficiency grants.
static WAVE_11_ARMOR_TRAINING_BINDINGS: LazyLock<Vec<(String, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/armor-training-bindings.v1-1.6.0-alpha.11.consolidated.1.json"
    ))
    .expect("validated armor training class revisions")
});

static WAVE_11_REST_FEATURE_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/rest-feature-bindings.v1-1.6.0-alpha.11.consolidated.1.json"
    ))
    .expect("validated consolidated alpha.11 rest feature bindings")
});

static EQUIPMENT_ALPHA_1_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.1.json"
    ))
    .expect("validated alpha.1 equipment errata bindings")
});

static EQUIPMENT_ALPHA_2_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.2.json"
    ))
    .expect("validated alpha.2 equipment errata bindings")
});

static EQUIPMENT_ALPHA_3_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.3.json"
    ))
    .expect("validated alpha.3 equipment errata bindings")
});

static EQUIPMENT_ALPHA_4_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.4.json"
    ))
    .expect("validated alpha.4 equipment errata bindings")
});

static EQUIPMENT_ALPHA_6_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.6.json"
    ))
    .expect("validated alpha.6 equipment errata bindings")
});

static EQUIPMENT_ALPHA_7_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.7.json"
    ))
    .expect("validated alpha.7 equipment errata bindings")
});

static EQUIPMENT_ALPHA_8_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.8.json"
    ))
    .expect("validated alpha.8 equipment errata bindings")
});

static EQUIPMENT_ALPHA_9_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.9.json"
    ))
    .expect("validated alpha.9 equipment errata bindings")
});

static EQUIPMENT_CONSOLIDATED_1_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.10.consolidated.1.json"
    ))
    .expect("validated consolidated equipment errata bindings")
});

static EQUIPMENT_WAVE_11_CONSOLIDATED_1_BINDINGS: LazyLock<Vec<(String, i32, i32)>> =
    LazyLock::new(|| {
        serde_json::from_str(include_str!(
            "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.11.consolidated.1.json"
        ))
        .expect("validated consolidated alpha.11 equipment errata bindings")
    });

static WAVE_13_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.13.consolidated.1.json"
    ))
    .expect("validated alpha.13 legacy-bindings")
});

static WAVE_14_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.14.consolidated.1.json"
    ))
    .expect("validated alpha.14 legacy-bindings")
});

static WAVE_12_BINDINGS: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/legacy-bindings.v1-1.6.0-alpha.12.consolidated.1.json"
    ))
    .expect("validated alpha.12 legacy-bindings")
});

static WAVE_12_EQUIPMENT: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.12.consolidated.1.json"
    ))
    .expect("validated alpha.12 equipment-errata")
});

static WAVE_13_EQUIPMENT: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.13.consolidated.1.json"
    ))
    .expect("validated alpha.13 equipment-errata")
});

static WAVE_14_EQUIPMENT: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/equipment-errata.v1-1.6.0-alpha.14.consolidated.1.json"
    ))
    .expect("validated alpha.14 equipment-errata")
});

static WAVE_12_REST_FEATURES: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/rest-feature-bindings.v1-1.6.0-alpha.12.consolidated.1.json"
    ))
    .expect("validated alpha.12 rest-feature-bindings")
});

static WAVE_13_REST_FEATURES: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/rest-feature-bindings.v1-1.6.0-alpha.13.consolidated.1.json"
    ))
    .expect("validated alpha.13 rest-feature-bindings")
});

static WAVE_14_REST_FEATURES: LazyLock<Vec<(String, i32, i32)>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../contracts/rules/rest-feature-bindings.v1-1.6.0-alpha.14.consolidated.1.json"
    ))
    .expect("validated alpha.14 rest-feature-bindings")
});

static FOCUSED_CASTING_PINS: LazyLock<Value> = LazyLock::new(|| {
    json!({
        "pack": "official.tasha",
        "source": "tasha",
        "feature": "feature.tasha.classfeature-spellcaster-sidekick-tce-20-focused-casting",
        "releases": [
            {"version":"1.6.0-alpha.2", "revision":7,
             "digest":"3f4c983c963cf326087f02e84a3c6765f8adda23a5e4bb405e0c4e9e251adc80"},
            {"version":"1.6.0-alpha.3", "revision":8,
             "digest":"c09e52574d00f1d29bf4fe7b86716461f017bbc75ecc43a30b74054fe36c1d18"},
        ]
    })
});

/// Pins match the canonical contents of the two published unscoped declarations.
/// Both catalog import and the installed-release reader use these identities.
pub fn focused_casting_pins() -> &'static Value {
    &FOCUSED_CASTING_PINS
}

pub(crate) fn focused_casting_revision(pack: &Pack) -> Option<i32> {
    let pins = focused_casting_pins();
    if pins["pack"] != pack.manifest.id {
        return None;
    }
    let pin = pins["releases"]
        .as_array()?
        .iter()
        .find(|pin| pin["version"] == pack.manifest.version)?;
    // Match the digest recorded by catalog storage without editing the payload.
    let bytes = serde_json::to_vec(&serde_json::to_value(pack).ok()?).ok()?;
    let digest = hex::encode(Sha256::digest(bytes));
    if pin["digest"] != digest {
        return None;
    }
    i32::try_from(pin["revision"].as_i64()?).ok()
}

pub fn revision(pack: &str, version: &str, entry: &str, revision: i32) -> Option<i32> {
    let bindings = match version {
        "1.3.0" => return Some(revision),
        "1.4.0" => &BUILDER_BINDINGS,
        "1.5.0" => &MAGIC_BINDINGS,
        "1.6.0-alpha.1" => &PARITY_ALPHA_1_BINDINGS,
        "1.6.0-alpha.2" => &PARITY_ALPHA_2_BINDINGS,
        "1.6.0-alpha.3" => &PARITY_ALPHA_3_BINDINGS,
        "1.6.0-alpha.4" => &PARITY_ALPHA_4_BINDINGS,
        "1.6.0-alpha.5" => &PARITY_ALPHA_5_BINDINGS,
        "1.6.0-alpha.6" => &PARITY_ALPHA_6_BINDINGS,
        "1.6.0-alpha.7" => &PARITY_ALPHA_7_BINDINGS,
        "1.6.0-alpha.8" => &PARITY_ALPHA_8_BINDINGS,
        "1.6.0-alpha.9" => &PARITY_ALPHA_9_BINDINGS,
        PARITY_CONSOLIDATED_1 => &PARITY_CONSOLIDATED_1_BINDINGS,
        PARITY_WAVE_11_CONSOLIDATED_1 => &PARITY_WAVE_11_CONSOLIDATED_1_BINDINGS,
        PARITY_WAVE_12 => &WAVE_12_BINDINGS,
        PARITY_WAVE_13 => &WAVE_13_BINDINGS,
        PARITY_WAVE_14 => &WAVE_14_BINDINGS,
        _ => return None,
    };
    bound_revision(bindings, pack, entry, revision)
}

/// Historical equipment corrections still required by a qualified Rules Parity preview.
pub fn equipment_revision(pack: &str, version: &str, entry: &str, revision: i32) -> Option<i32> {
    let bindings = match version {
        "1.6.0-alpha.1" => &EQUIPMENT_ALPHA_1_BINDINGS,
        "1.6.0-alpha.2" => &EQUIPMENT_ALPHA_2_BINDINGS,
        "1.6.0-alpha.3" => &EQUIPMENT_ALPHA_3_BINDINGS,
        "1.6.0-alpha.4" => &EQUIPMENT_ALPHA_4_BINDINGS,
        "1.6.0-alpha.6" => &EQUIPMENT_ALPHA_6_BINDINGS,
        "1.6.0-alpha.7" => &EQUIPMENT_ALPHA_7_BINDINGS,
        "1.6.0-alpha.8" => &EQUIPMENT_ALPHA_8_BINDINGS,
        "1.6.0-alpha.9" => &EQUIPMENT_ALPHA_9_BINDINGS,
        PARITY_CONSOLIDATED_1 => &EQUIPMENT_CONSOLIDATED_1_BINDINGS,
        PARITY_WAVE_11_CONSOLIDATED_1 => &EQUIPMENT_WAVE_11_CONSOLIDATED_1_BINDINGS,
        PARITY_WAVE_12 => &WAVE_12_EQUIPMENT,
        PARITY_WAVE_13 => &WAVE_13_EQUIPMENT,
        PARITY_WAVE_14 => &WAVE_14_EQUIPMENT,
        _ => return None,
    };
    bound_revision(bindings, pack, entry, revision)
}

/// Resolves exact acquired features whose rest mechanics are still qualified.
pub fn rest_feature_revision(pack: &str, version: &str, entry: &str, selected: i32) -> Option<i32> {
    let scoped = match version {
        PARITY_WAVE_11_CONSOLIDATED_1 => &*WAVE_11_REST_FEATURE_BINDINGS,
        PARITY_WAVE_12 => &*WAVE_12_REST_FEATURES,
        PARITY_WAVE_13 => &*WAVE_13_REST_FEATURES,
        PARITY_WAVE_14 => &*WAVE_14_REST_FEATURES,
        _ => return revision(pack, version, entry, selected),
    };
    bound_revision(scoped, pack, entry, selected)
        .or_else(|| revision(pack, version, entry, selected))
}

fn binding_key(pack: &str, entry: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(pack.as_bytes());
    hash.update(b"/");
    hash.update(entry.as_bytes());
    hex::encode(hash.finalize())
}

fn bound_revision(
    bindings: &[(String, i32, i32)],
    pack: &str,
    entry: &str,
    revision: i32,
) -> Option<i32> {
    let key = binding_key(pack, entry);
    let index = bindings
        .binary_search_by(|(digest, _, _)| digest.cmp(&key))
        .ok()?;
    let (_, qualified, old) = &bindings[index];
    (*qualified == revision).then_some(*old)
}

impl EntryRef {
    pub fn uses_revised_armor_training(&self) -> bool {
        self.pack_id == "official.phb-2024"
            && self.entry_id.starts_with("class.")
            && (self.legacy_revision().is_some()
                || (self.pack_version == PARITY_WAVE_11_CONSOLIDATED_1
                    && WAVE_11_ARMOR_TRAINING_BINDINGS
                        .binary_search(&(binding_key(&self.pack_id, &self.entry_id), self.revision))
                        .is_ok()))
    }

    pub fn legacy_revision(&self) -> Option<i32> {
        revision(
            &self.pack_id,
            &self.pack_version,
            &self.entry_id,
            self.revision,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PARITY_CONSOLIDATED_1, PARITY_WAVE_11_CONSOLIDATED_1, PARITY_WAVE_12, PARITY_WAVE_13,
        equipment_revision, rest_feature_revision, revision,
    };

    #[test]
    fn editorial_bindings_require_exact_sources_and_exclude_converted_templates() {
        let version = super::PARITY_WAVE_14;
        for (pack, entry, selected) in [
            (
                "official.phb-2014",
                "condition.phb-2014.condition-exhaustion",
                1,
            ),
            (
                "official.phb-2024",
                "condition.phb-2024.condition-exhaustion",
                2,
            ),
        ] {
            assert_eq!(revision(pack, version, entry, selected), Some(1));
            assert_eq!(revision(pack, version, entry, selected + 1), None);
            assert_eq!(revision("homebrew.demo", version, entry, selected), None);
        }
        let dmg = "official.dmg";
        let rod = "magic-item.dmg.rod-of-alertness";
        assert_eq!(equipment_revision(dmg, version, rod, 19), Some(5));
        assert_eq!(equipment_revision(dmg, version, rod, 18), None);
        assert_eq!(equipment_revision("homebrew.demo", version, rod, 19), None);
        assert_eq!(
            equipment_revision(dmg, version, "magic-item.dmg.defender", 19),
            None
        );
    }

    #[test]
    fn alpha_thirteen_resolves_only_rebound_equipment_revisions() {
        let official = "official.dmg";
        let model = "magic-item.dmg.defender";
        assert_eq!(
            equipment_revision(official, PARITY_WAVE_12, model, 17),
            Some(5)
        );
        assert_eq!(
            equipment_revision(official, PARITY_WAVE_13, model, 18),
            Some(5)
        );
        assert_eq!(
            equipment_revision(official, PARITY_WAVE_13, model, 17),
            None
        );
        assert_eq!(
            equipment_revision("homebrew.fixture", PARITY_WAVE_13, model, 18),
            None
        );
        assert_eq!(
            equipment_revision(
                official,
                PARITY_WAVE_13,
                "magic-item.dmg.defender-longsword",
                12
            ),
            None
        );
        assert_eq!(
            equipment_revision(
                official,
                PARITY_WAVE_13,
                "magic-item.dmg.rod-of-alertness",
                18
            ),
            Some(5)
        );
        assert_eq!(
            equipment_revision(
                "official.tasha",
                PARITY_WAVE_13,
                "magic-item.tasha.teeth-of-dahlver-nar",
                14
            ),
            Some(5)
        );
        assert_eq!(
            equipment_revision(
                "official.fizban",
                PARITY_WAVE_13,
                "magic-item.fizban.platinum-scarf",
                1
            ),
            Some(1)
        );
    }

    #[test]
    fn consolidated_lock_keeps_declarative_sources_out_of_the_historical_tables() {
        let phb = "official.phb-2024";
        for (version, portent, shield) in [
            (PARITY_CONSOLIDATED_1, 14, 15),
            (PARITY_WAVE_11_CONSOLIDATED_1, 15, 16),
        ] {
            for (entry, selected) in [
                ("condition.phb-2024.condition-charmed", 2),
                (
                    "feature.phb-2024.subclassfeature-wizard-xphb-diviner-xphb-3-portent",
                    portent,
                ),
            ] {
                assert_eq!(revision(phb, version, entry, selected), None);
            }
            assert_eq!(
                equipment_revision(
                    "official.dmg",
                    version,
                    "magic-item.dmg.arrow-catching-shield",
                    shield,
                ),
                None
            );
        }
    }

    #[test]
    fn wave_11_consolidated_bindings_require_the_qualified_pack_version_and_revision() {
        let version = PARITY_WAVE_11_CONSOLIDATED_1;
        let pack = "official.phb-2024";
        for (entry, selected, historical) in [
            ("resource.phb-2024.cleric-channel-divinity-1-1", 1, 1),
            ("resource.phb-2024.fighter-psi-warrior-number-1-2", 1, 1),
        ] {
            assert_eq!(revision(pack, version, entry, selected), Some(historical));
            assert_eq!(
                revision("official.phb-2014", version, entry, selected),
                None
            );
            assert_eq!(revision(pack, version, entry, selected + 1), None);
            assert_eq!(
                revision(pack, "1.6.0-alpha.11.consolidated.2", entry, selected),
                None
            );
        }
    }

    #[test]
    fn wave_11_rest_features_match_only_their_exact_scope() {
        let version = PARITY_WAVE_11_CONSOLIDATED_1;
        let pack = "official.phb-2024";
        for entry in [
            "feature.phb-2024.classfeature-bard-xphb-1-bardic-inspiration",
            "feature.phb-2024.classfeature-bard-xphb-5-font-of-inspiration",
            "feature.phb-2024.classfeature-druid-xphb-5-wild-resurgence",
        ] {
            assert_eq!(rest_feature_revision(pack, version, entry, 15), Some(3));
            assert_eq!(revision(pack, version, entry, 15), None);
            assert_eq!(
                rest_feature_revision("official.phb-2014", version, entry, 15),
                None
            );
            assert_eq!(rest_feature_revision(pack, version, entry, 14), None);
            assert_eq!(
                rest_feature_revision(pack, "1.6.0-alpha.11.consolidated.2", entry, 15),
                None
            );
        }
        assert_eq!(
            rest_feature_revision(pack, version, "spell.phb-2024.n-3-haste", 15),
            None
        );
    }

    #[test]
    fn wave_12_bindings_are_specific_to_the_adapter_and_acquired_revision() {
        let pack = "official.phb-2024";
        let version = PARITY_WAVE_12;
        let font = "feature.phb-2024.classfeature-bard-xphb-5-font-of-inspiration";
        let pool = "resource.phb-2024.cleric-channel-divinity-1-1";
        let item = "magic-item.dmg.armor-of-vulnerability-bludgeoning";
        assert_eq!(rest_feature_revision(pack, version, font, 16), Some(3));
        assert_eq!(rest_feature_revision(pack, version, font, 15), None);
        assert_eq!(revision(pack, version, font, 16), None);
        assert_eq!(revision(pack, version, pool, 1), Some(1));
        assert_eq!(revision(pack, version, pool, 2), None);
        assert_eq!(
            revision(pack, version, "spell.phb-2024.n-3-haste", 16),
            None
        );
        assert_eq!(
            equipment_revision("official.dmg", version, item, 1),
            Some(1)
        );
        assert_eq!(equipment_revision("homebrew.demo", version, item, 1), None);
        assert_eq!(equipment_revision("official.dmg", version, item, 2), None);
        let stone = "magic-item.dmg.ioun-stone-protection";
        assert_eq!(
            equipment_revision("official.dmg", version, stone, 17),
            Some(5)
        );
        assert_eq!(equipment_revision("official.dmg", version, stone, 16), None);
        assert_eq!(
            equipment_revision("official.dmg", version, "magic-item.dmg.staff-of-power", 17),
            None
        );
        assert_eq!(
            equipment_revision("official.dmg", "1.6.0-alpha.12", item, 1),
            None
        );
    }

    #[test]
    fn wave_13_general_bindings_require_the_qualified_pack_and_revision() {
        let revised = "official.phb-2024";
        for resource in [
            "resource.phb-2024.cleric-channel-divinity-1-1",
            "resource.phb-2024.druid-wild-shape-1-1",
        ] {
            assert_eq!(revision(revised, PARITY_WAVE_13, resource, 1), Some(1));
            assert_eq!(revision(revised, PARITY_WAVE_13, resource, 2), None);
            assert_eq!(
                revision("official.phb-2014", PARITY_WAVE_13, resource, 1),
                None
            );
            assert_eq!(
                revision(revised, "1.6.0-alpha.13.consolidated.2", resource, 1),
                None
            );
        }
        for entry in [
            "spell.phb-2024.n-3-haste",
            "feature.phb-2024.classfeature-bard-xphb-5-font-of-inspiration",
        ] {
            assert_eq!(revision(revised, PARITY_WAVE_13, entry, 17), None);
        }
        let classic = "official.phb-2014";
        let disease = "condition.phb-2014.disease-filth-fever";
        assert_eq!(revision(classic, PARITY_WAVE_12, disease, 13), Some(3));
        assert_eq!(revision(classic, PARITY_WAVE_13, disease, 13), None);
        assert_eq!(revision(classic, PARITY_WAVE_13, disease, 14), Some(3));
        let fighter = "class.phb-2014.fighter";
        assert_eq!(revision(classic, PARITY_WAVE_12, fighter, 13), Some(3));
        assert_eq!(revision(classic, PARITY_WAVE_13, fighter, 13), None);
        assert_eq!(revision(classic, PARITY_WAVE_13, fighter, 14), None);
    }

    #[test]
    fn wave_13_rest_feature_bindings_qualify_only_the_three_acquired_printings() {
        let version = "1.6.0-alpha.13.consolidated.1";
        for feature in [
            "feature.phb-2024.classfeature-bard-xphb-1-bardic-inspiration",
            "feature.phb-2024.classfeature-bard-xphb-5-font-of-inspiration",
            "feature.phb-2024.classfeature-druid-xphb-5-wild-resurgence",
        ] {
            assert_eq!(
                rest_feature_revision("official.phb-2024", version, feature, 17),
                Some(3)
            );
            assert_eq!(
                rest_feature_revision("official.phb-2024", version, feature, 16),
                None
            );
            assert_eq!(
                rest_feature_revision("homebrew.atelier", version, feature, 17),
                None
            );
            assert_eq!(
                rest_feature_revision("official.phb-2024", "1.6.0-alpha.13", feature, 17),
                None
            );
        }
    }

    #[test]
    fn resolves_only_the_qualified_magic_conditions_revisions() {
        let condition = "condition.phb-2014.condition-grappled";
        let phb = "official.phb-2014";
        assert_eq!(revision(phb, "1.5.0", condition, 5), Some(3));
        assert_eq!(revision(phb, "1.5.0", condition, 4), None);
        assert_eq!(revision(phb, "1.4.0", condition, 4), Some(3));
        assert_eq!(revision(phb, "1.4.0", condition, 5), None);
        assert_eq!(revision(phb, "1.6.0", condition, 5), None);
        assert_eq!(revision("unverified.phb", "1.5.0", condition, 5), None);
        assert_eq!(
            revision(
                "official.phb-2024",
                "1.5.0",
                "condition.phb-2024.condition-exhaustion",
                1,
            ),
            Some(1)
        );
    }

    #[test]
    fn resolves_only_the_qualified_rules_parity_lock() {
        let edition = "official.phb-2024";
        let haste = "spell.phb-2024.n-3-haste";
        assert_eq!(revision(edition, "1.6.0-alpha.1", haste, 6), Some(3));
        assert_eq!(revision(edition, "1.6.0-alpha.1", haste, 5), None);
        assert_eq!(revision(edition, "1.6.0-alpha.4", haste, 6), None);
        assert_eq!(revision(edition, "1.6.0-alpha.4", haste, 9), Some(3));
        assert_eq!(revision(edition, "1.6.0-alpha.5", haste, 9), None);
        assert_eq!(revision(edition, "1.6.0", haste, 6), None);
        assert_eq!(revision("unverified.phb", "1.6.0-alpha.1", haste, 6), None);
        let classic = "official.phb-2014";
        let ki = "feature.phb-2014.classfeature-monk-phb-2-ki";
        assert_eq!(revision(classic, "1.6.0-alpha.2", ki, 7), Some(3));
        assert_eq!(revision(classic, "1.6.0-alpha.2", ki, 6), None);
        assert_eq!(revision(classic, "1.6.0-alpha.1", ki, 7), None);
        assert_eq!(revision(classic, "1.6.0-alpha.3", ki, 8), Some(3));
        assert_eq!(revision(classic, "1.6.0-alpha.3", ki, 7), None);
    }

    #[test]
    fn resolves_each_release_in_the_mixed_rules_parity_lock() {
        let phb = "official.phb-2024";
        let haste = "spell.phb-2024.n-3-haste";
        let dmg = "official.dmg";
        let potion = "magic-item.dmg.potion-of-healing";
        let staff = "magic-item.dmg.staff-of-power";
        assert_eq!(revision(phb, "1.6.0-alpha.5", haste, 10), Some(3));
        assert_eq!(revision(phb, "1.6.0-alpha.5", haste, 9), None);
        assert_eq!(revision(phb, "1.6.0-alpha.6", haste, 10), None);
        assert_eq!(revision(dmg, "1.6.0-alpha.6", potion, 11), Some(3));
        assert_eq!(revision(dmg, "1.6.0-alpha.5", potion, 10), None);
        assert_eq!(revision(dmg, "1.6.0-alpha.7", potion, 10), None);
        assert_eq!(equipment_revision(dmg, "1.6.0-alpha.6", staff, 11), Some(5));
        assert_eq!(equipment_revision(dmg, "1.6.0-alpha.6", staff, 10), None);
    }

    #[test]
    fn resolves_only_exact_alpha_7_revisions() {
        let version = "1.6.0-alpha.7";
        let phb = "official.phb-2024";
        let haste = "spell.phb-2024.n-3-haste";
        let charmed = "condition.phb-2024.condition-charmed";
        assert_eq!(revision(phb, version, haste, 11), Some(3));
        assert_eq!(revision(phb, version, haste, 10), None);
        assert_eq!(revision(phb, version, haste, 12), None);
        assert_eq!(revision(phb, version, charmed, 1), Some(1));
        assert_eq!(revision(phb, version, charmed, 2), None);
        assert_eq!(revision("official.phb-2014", version, charmed, 1), None);
        assert_eq!(revision("unverified.phb", version, haste, 11), None);
        assert_eq!(revision(phb, "1.6.0-alpha.8", haste, 11), None);
    }

    #[test]
    fn resolves_only_equipment_that_still_needs_an_alpha_7_adapter() {
        let version = "1.6.0-alpha.7";
        let dmg = "official.dmg";
        let armor = "magic-item.dmg.armor-of-vulnerability-bludgeoning";
        assert_eq!(equipment_revision(dmg, version, armor, 1), Some(1));
        assert_eq!(equipment_revision(dmg, version, armor, 2), None);
        assert_eq!(equipment_revision(dmg, "1.6.0-alpha.6", armor, 1), None);
        assert_eq!(
            equipment_revision(dmg, version, "magic-item.dmg.sword-of-kas", 11),
            None
        );
        assert_eq!(
            equipment_revision(
                dmg,
                version,
                "magic-item.dmg.shield-of-missile-attraction",
                12
            ),
            None
        );
    }

    #[test]
    fn resolves_only_exact_alpha_8_spell_revisions() {
        let version = "1.6.0-alpha.8";
        let phb = "official.phb-2024";
        for spell in ["spell.phb-2024.n-3-haste", "spell.phb-2024.n-3-slow"] {
            assert_eq!(revision(phb, version, spell, 12), Some(3));
            assert_eq!(revision(phb, version, spell, 11), None);
            assert_eq!(revision(phb, version, spell, 13), None);
            assert_eq!(revision("official.phb-2014", version, spell, 12), None);
            assert_eq!(revision(phb, "1.6.0-alpha.9", spell, 12), None);
        }
    }

    #[test]
    fn alpha_8_declarations_do_not_reactivate_the_old_handlers() {
        let version = "1.6.0-alpha.8";
        let phb = "official.phb-2024";
        let charmed = "condition.phb-2024.condition-charmed";
        assert_eq!(revision(phb, "1.6.0-alpha.7", charmed, 1), Some(1));
        assert_eq!(revision(phb, version, charmed, 2), None);
        assert_eq!(revision(phb, version, charmed, 1), None);
        assert_eq!(
            revision(
                "official.phb-2014",
                version,
                "condition.phb-2014.condition-charmed",
                1
            ),
            Some(1)
        );
        for (pack, portent) in [
            (
                "official.phb-2014",
                "feature.phb-2014.subclassfeature-wizard-phb-divination-phb-2-portent",
            ),
            (
                "official.phb-2014",
                "feature.phb-2014.subclassfeature-wizard-phb-divination-phb-14-greater-portent",
            ),
            (
                phb,
                "feature.phb-2024.subclassfeature-wizard-xphb-diviner-xphb-3-portent",
            ),
            (
                phb,
                "feature.phb-2024.subclassfeature-wizard-xphb-diviner-xphb-14-greater-portent",
            ),
        ] {
            assert_eq!(revision(pack, "1.6.0-alpha.7", portent, 11), Some(3));
            assert_eq!(revision(pack, version, portent, 11), None);
            assert_eq!(revision(pack, version, portent, 12), None);
        }
    }

    #[test]
    fn resolves_only_equipment_that_still_needs_an_alpha_8_adapter() {
        let version = "1.6.0-alpha.8";
        let dmg = "official.dmg";
        let staff = "magic-item.dmg.staff-of-power";
        assert_eq!(equipment_revision(dmg, version, staff, 13), Some(5));
        assert_eq!(equipment_revision(dmg, version, staff, 12), None);
        let armor = "magic-item.dmg.armor-of-vulnerability-bludgeoning";
        assert_eq!(equipment_revision(dmg, version, armor, 1), Some(1));
        assert_eq!(equipment_revision(dmg, version, armor, 2), None);
        for (item, revision) in [
            ("magic-item.dmg.arrow-catching-shield", 13),
            ("magic-item.dmg.shield-of-missile-attraction", 13),
            ("magic-item.dmg.sword-of-kas", 12),
        ] {
            assert_eq!(equipment_revision(dmg, version, item, revision), None);
        }
    }

    #[test]
    fn resolves_only_the_selected_releases_in_the_alpha_9_mixed_lock() {
        let current = "1.6.0-alpha.9";
        let retained = "1.6.0-alpha.8";
        let revised = "official.phb-2024";
        for spell in ["spell.phb-2024.n-3-haste", "spell.phb-2024.n-3-slow"] {
            assert_eq!(revision(revised, retained, spell, 12), Some(3));
            assert_eq!(revision(revised, current, spell, 13), Some(3));
            assert_eq!(revision(revised, current, spell, 12), None);
            assert_eq!(revision(revised, current, spell, 14), None);
            assert_eq!(revision(revised, "1.6.0-alpha.10", spell, 13), None);
        }
        let classic = "official.phb-2014";
        let haste = "spell.phb-2014.n-3-haste";
        assert_eq!(revision(classic, retained, haste, 12), Some(3));
        assert_eq!(revision(classic, current, haste, 12), None);
        assert_eq!(revision(revised, current, haste, 13), None);
    }

    #[test]
    fn alpha_9_preserves_declarations_and_exact_equipment_fallbacks() {
        let current = "1.6.0-alpha.9";
        let revised = "official.phb-2024";
        assert_eq!(
            revision(revised, current, "condition.phb-2024.condition-charmed", 2),
            None
        );
        for feature in [
            "feature.phb-2024.subclassfeature-wizard-xphb-diviner-xphb-3-portent",
            "feature.phb-2024.subclassfeature-wizard-xphb-diviner-xphb-14-greater-portent",
        ] {
            assert_eq!(revision(revised, current, feature, 13), None);
        }
        let dmg = "official.dmg";
        let staff = "magic-item.dmg.staff-of-power";
        assert_eq!(equipment_revision(dmg, current, staff, 14), Some(5));
        assert_eq!(equipment_revision(dmg, current, staff, 13), None);
        assert_eq!(
            equipment_revision(
                dmg,
                current,
                "magic-item.dmg.armor-of-vulnerability-bludgeoning",
                1
            ),
            Some(1)
        );
        for (item, revision) in [
            ("magic-item.dmg.arrow-catching-shield", 14),
            ("magic-item.dmg.shield-of-missile-attraction", 14),
            ("magic-item.dmg.sword-of-kas", 13),
        ] {
            assert_eq!(equipment_revision(dmg, current, item, revision), None);
        }
    }
}
