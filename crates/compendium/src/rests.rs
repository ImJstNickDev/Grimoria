//! Core recovery rules driven by declared rest type and physical die results.

use serde::{Deserialize, Serialize};

use crate::hit_points::HitPoints;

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
