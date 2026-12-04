//! Classification of a release-scoped entry or an inventory snapshot of it.
use std::collections::BTreeSet;

use serde_json::Value;

use crate::{Pack, ValidationError};

pub const SHIELD: &str = "grimoria:equipment/shield";
pub const ARMOR: &str = "grimoria:equipment/armor";

const COMMON: &[&str] = &[
    SHIELD,
    ARMOR,
    "grimoria:armor/light",
    "grimoria:armor/medium",
    "grimoria:armor/heavy",
    "grimoria:equipment/weapon",
    "grimoria:equipment/magical",
    "grimoria:material/silver",
    "grimoria:material/adamantine",
];

pub fn effective_kind(mechanics: &Value) -> Option<&str> {
    mechanics["baseKind"]
        .as_str()
        .or_else(|| mechanics["kind"].as_str())
}

pub fn base_data(mechanics: &Value) -> &Value {
    mechanics.get("baseData").unwrap_or(&mechanics["data"])
}

fn intrinsic(kind: &str, data: &Value, tag: &str) -> bool {
    match tag {
        SHIELD => kind == "shield",
        ARMOR => kind == "armor",
        "grimoria:equipment/weapon" => kind == "weapon",
        "grimoria:equipment/magical" => kind == "magic-item",
        tag if tag.starts_with("grimoria:armor/") => {
            kind == "armor" && tag.strip_prefix("grimoria:armor/") == data["category"].as_str()
        }
        _ => false,
    }
}

fn derived(tag: &str) -> bool {
    tag.starts_with("grimoria:equipment/") || tag.starts_with("grimoria:armor/")
}

pub fn equipment_has_tag(mechanics: &Value, tag: &str) -> bool {
    let Some(kind) = effective_kind(mechanics) else {
        return false;
    };
    intrinsic(kind, base_data(mechanics), tag)
        || mechanics["kind"]
            .as_str()
            .is_some_and(|k| intrinsic(k, &mechanics["data"], tag))
        || (!derived(tag)
            && [&mechanics["data"], base_data(mechanics)]
                .iter()
                .any(|data| {
                    data["semanticTags"]
                        .as_array()
                        .is_some_and(|tags| tags.iter().any(|t| t.as_str() == Some(tag)))
                }))
}

/// A directly transcribed item has no pack namespace or pinned catalog dependencies.
pub fn valid_unpacked_memberships(kind: &str, data: &Value) -> bool {
    data["semanticTags"]
        .as_array()
        .into_iter()
        .flatten()
        .all(|v| {
            v.as_str().is_some_and(|tag| {
                COMMON.contains(&tag) && (!derived(tag) || intrinsic(kind, data, tag))
            })
        })
}

pub(crate) fn check_pack(pack: &Pack) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    let mut custom = BTreeSet::new();
    for (index, entry) in pack.entries.iter().enumerate() {
        if let Some(tag) = entry.data["semanticCategory"].as_str() {
            if tag.split_once(':').map(|(ns, _)| ns) != Some(&pack.manifest.id)
                || tag.starts_with("grimoria:")
                || !custom.insert(tag)
            {
                errors.push(ValidationError::new(
                    format!("/entries/{index}/data/semanticCategory"),
                    "invalid_category",
                    "Namespace riservato, esterno o categoria duplicata.",
                ));
            }
        }
    }
    for (index, entry) in pack.entries.iter().enumerate() {
        let known = |tag: &str| COMMON.contains(&tag) || custom.contains(tag);
        if let Some(tags) = entry.data["semanticTags"].as_array() {
            for (i, tag) in tags.iter().filter_map(Value::as_str).enumerate() {
                if !known(tag) || (derived(tag) && !intrinsic(&entry.kind, &entry.data, tag)) {
                    errors.push(ValidationError::new(
                        format!("/entries/{index}/data/semanticTags/{i}"),
                        "invalid_membership",
                        "La categoria deve essere definita e coerente con il profilo meccanico.",
                    ));
                }
            }
        }
        if let Some(rules) = entry.data.get("rules")
            && crate::rules::within_limits(rules)
            && let Ok(definition) =
                serde_json::from_value::<crate::rules::Definition>(rules.clone())
            && definition
                .requires
                .as_ref()
                .is_some_and(|predicate| !predicate.tags_known(&known))
        {
            errors.push(ValidationError::new(
                format!("/entries/{index}/data/rules/requires"),
                "unknown_tag",
                "Il predicato usa una categoria non definita dalla piattaforma o dal pack.",
            ));
        }
    }
    errors
}
