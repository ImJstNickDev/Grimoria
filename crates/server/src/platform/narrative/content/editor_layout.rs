use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Number;

use super::{Problem, Result};
use crate::platform::narrative::valid_id;

// Drafts may exceed the execution limit while the author reorganizes them.
const MAX_POSITIONS: usize = 360;
const MAX_GROUPS: usize = 60;
const MAX_MEMBERSHIPS: usize = 360;
const MAX_LAYOUT_BYTES: usize = 64 * 1024;
const MAX_COORDINATE: f64 = 1_000_000.0;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::platform::narrative) struct EditorLayout {
    version: u8,
    positions: BTreeMap<String, Point>,
    groups: Vec<Group>,
    #[serde(skip_serializing_if = "Option::is_none")]
    viewport: Option<Viewport>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Point {
    x: Number,
    y: Number,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Viewport {
    x: Number,
    y: Number,
    zoom: Number,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Group {
    id: String,
    title: String,
    nodes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    comment: Option<String>,
}

impl EditorLayout {
    pub(super) fn validate(&self) -> Result<()> {
        let within_bounds = self.version == 1
            && self.positions.len() <= MAX_POSITIONS
            && self.groups.len() <= MAX_GROUPS
            && self
                .groups
                .iter()
                .map(|group| group.nodes.len())
                .sum::<usize>()
                <= MAX_MEMBERSHIPS
            && serde_json::to_vec(self).is_ok_and(|bytes| bytes.len() <= MAX_LAYOUT_BYTES);
        let valid_positions = self
            .positions
            .iter()
            .all(|(id, point)| valid_id(id) && valid_coordinates(&point.x, &point.y));
        let valid_viewport = self.viewport.as_ref().is_none_or(|viewport| {
            valid_coordinates(&viewport.x, &viewport.y)
                && viewport
                    .zoom
                    .as_f64()
                    .is_some_and(|zoom| (0.05..=8.0).contains(&zoom))
        });
        let mut group_ids = BTreeSet::new();
        let valid_groups = self.groups.iter().all(|group| {
            let mut members = BTreeSet::new();
            valid_id(&group.id)
                && group_ids.insert(&group.id)
                && !group.title.trim().is_empty()
                && valid_text(&group.title, 160)
                && group
                    .comment
                    .as_ref()
                    .is_none_or(|comment| valid_text(comment, 2_000))
                && group
                    .nodes
                    .iter()
                    .all(|node| valid_id(node) && members.insert(node))
        });
        if !(within_bounds && valid_positions && valid_viewport && valid_groups) {
            return Err(Problem::bad(
                "La disposizione dell’editor non è valida o supera i limiti.",
            ));
        }
        Ok(())
    }
}

fn valid_text(value: &str, max_chars: usize) -> bool {
    !value.contains('\0') && value.chars().count() <= max_chars
}

fn valid_coordinates(x: &Number, y: &Number) -> bool {
    [x, y].into_iter().all(|coordinate| {
        coordinate
            .as_f64()
            .is_some_and(|value| value.abs() <= MAX_COORDINATE)
    })
}
