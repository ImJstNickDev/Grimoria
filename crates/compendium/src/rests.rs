//! Core recovery rules driven by declared rest type and physical die results.

use serde::{Deserialize, Serialize};

use crate::{builder::EntryRef, hit_points::HitPoints, legacy::rest_feature_revision};

/// Returns the Font of Inspiration that extends a qualified Bardic Inspiration pool.
pub fn bardic_inspiration_font(inspiration: &EntryRef) -> Option<&'static str> {
    if rest_feature_revision(
        &inspiration.pack_id,
        &inspiration.pack_version,
        &inspiration.entry_id,
        inspiration.revision,
    ) != Some(3)
    {
        return None;
    }
    match (inspiration.pack_id.as_str(), inspiration.entry_id.as_str()) {
        ("official.phb-2014", "feature.phb-2014.classfeature-bard-phb-1-bardic-inspiration") => {
            Some("feature.phb-2014.classfeature-bard-phb-5-font-of-inspiration")
        }
        ("official.phb-2024", "feature.phb-2024.classfeature-bard-xphb-1-bardic-inspiration") => {
            Some("feature.phb-2024.classfeature-bard-xphb-5-font-of-inspiration")
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RestKind {
    Short,
    Long,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum RestEdition {
    #[serde(rename = "2014")]
    Legacy,
    #[default]
    #[serde(rename = "2024")]
    Revised,
}

impl RestEdition {
    pub fn parse(configured: Option<&str>) -> Self {
        if configured == Some("2014") {
            Self::Legacy
        } else {
            Self::Revised
        }
    }

    pub fn requires_positive_hp(self, kind: RestKind) -> bool {
        self == Self::Revised || kind == RestKind::Long
    }

    pub fn recovered_hit_dice(self, level: Option<u32>, spent: u64) -> Option<u64> {
        let allowance = match self {
            Self::Legacy => u64::from((level.filter(|&level| level > 0)? / 2).max(1)),
            Self::Revised => spent,
        };
        Some(spent.min(allowance))
    }
}

pub fn hit_die_healing(
    edition: RestEdition,
    faces: u8,
    roll: u8,
    constitution: i32,
) -> Option<u32> {
    if !matches!(faces, 6 | 8 | 10 | 12) || !(1..=faces).contains(&roll) {
        return None;
    }
    let minimum = i32::from(edition == RestEdition::Revised);
    Some(i32::from(roll).saturating_add(constitution).max(minimum) as u32)
}

pub fn long_rest_hit_points(points: HitPoints) -> HitPoints {
    HitPoints {
        current: points.maximum,
        temporary: 0,
        ..points
    }
}

#[cfg(test)]
#[test]
fn consolidated_bardic_inspiration_retains_its_short_rest_source() {
    for (pack, entry, font, revisions) in [
        (
            "official.phb-2014",
            "feature.phb-2014.classfeature-bard-phb-1-bardic-inspiration",
            "feature.phb-2014.classfeature-bard-phb-5-font-of-inspiration",
            [12, 13],
        ),
        (
            "official.phb-2024",
            "feature.phb-2024.classfeature-bard-xphb-1-bardic-inspiration",
            "feature.phb-2024.classfeature-bard-xphb-5-font-of-inspiration",
            [14, 15],
        ),
    ] {
        for (version, revision) in [
            "1.6.0-alpha.10.consolidated.1",
            "1.6.0-alpha.11.consolidated.1",
        ]
        .into_iter()
        .zip(revisions)
        {
            let inspiration = EntryRef {
                pack_id: pack.into(),
                pack_version: version.into(),
                entry_id: entry.into(),
                revision,
            };
            assert_eq!(bardic_inspiration_font(&inspiration), Some(font));
            assert_eq!(
                bardic_inspiration_font(&EntryRef {
                    revision: revision - 1,
                    ..inspiration
                }),
                None
            );
        }
    }
}

#[cfg(test)]
#[test]
fn editorial_rest_features_require_the_reviewed_printing() {
    let official = "official.phb-2024";
    let editorial = "1.6.0-alpha.14.consolidated.1";
    let inspiration = "feature.phb-2024.classfeature-bard-xphb-1-bardic-inspiration";
    let font = "feature.phb-2024.classfeature-bard-xphb-5-font-of-inspiration";
    let resurgence = "feature.phb-2024.classfeature-druid-xphb-5-wild-resurgence";
    for feature in [inspiration, font, resurgence] {
        assert_eq!(
            rest_feature_revision(official, editorial, feature, 18),
            Some(3)
        );
        for (pack, version, revision) in [
            (official, editorial, 17),
            (official, editorial, 19),
            ("official.phb-2014", editorial, 18),
            ("homebrew.atelier", editorial, 18),
            (official, "1.6.0-alpha.14.consolidated.2", 18),
            (official, "1.6.0-alpha.13.consolidated.1", 18),
        ] {
            assert_eq!(
                rest_feature_revision(pack, version, feature, revision),
                None
            );
        }
    }
    assert_eq!(
        rest_feature_revision(official, editorial, "spell.phb-2024.n-3-haste", 18),
        None
    );
    let pool = EntryRef {
        pack_id: official.into(),
        pack_version: editorial.into(),
        entry_id: inspiration.into(),
        revision: 18,
    };
    assert_eq!(bardic_inspiration_font(&pool), Some(font));
    assert_eq!(
        bardic_inspiration_font(&EntryRef {
            revision: 17,
            ..pool
        }),
        None
    );
}
