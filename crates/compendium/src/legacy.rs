//! Revision correspondence for already qualified, specialized 1.3.0 handlers.
//! The private qualification checks the content of each selected source against both archives.
use crate::builder::EntryRef;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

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
        _ => return None,
    };
    bound_revision(bindings, pack, entry, revision)
}

fn bound_revision(
    bindings: &[(String, i32, i32)],
    pack: &str,
    entry: &str,
    revision: i32,
) -> Option<i32> {
    let mut hash = Sha256::new();
    hash.update(pack.as_bytes());
    hash.update(b"/");
    hash.update(entry.as_bytes());
    let key = hex::encode(hash.finalize());
    let index = bindings
        .binary_search_by(|(digest, _, _)| digest.cmp(&key))
        .ok()?;
    let (_, qualified, old) = &bindings[index];
    (*qualified == revision).then_some(*old)
}

impl EntryRef {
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
    use super::{equipment_revision, revision};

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
        assert_eq!(revision(dmg, "1.6.0-alpha.7", potion, 11), None);
        assert_eq!(equipment_revision(dmg, "1.6.0-alpha.6", staff, 11), Some(5));
        assert_eq!(equipment_revision(dmg, "1.6.0-alpha.6", staff, 10), None);
    }
}
