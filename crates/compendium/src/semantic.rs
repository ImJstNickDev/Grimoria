//! Classification of a release-scoped entry or an inventory snapshot of it.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

use serde::Deserialize;

use serde_json::Value;

use crate::{Pack, ValidationError};

pub const WEAPON: &str = "grimoria:equipment/weapon";
pub const SHIELD: &str = "grimoria:equipment/shield";
pub const ARMOR: &str = "grimoria:equipment/armor";

/// A catalog model acquired by selecting a concrete entry with a `variantOf` link.
pub fn requires_concrete_variant(data: &Value) -> bool {
    data["variantSelection"]["version"] == 1
}

#[derive(Deserialize)]
#[serde(tag = "source", rename_all = "camelCase", deny_unknown_fields)]
enum Membership {
    Kind { kind: String },
    Category { kind: String, category: String },
    Declared,
}

impl Membership {
    fn matches(&self, entry_kind: &str, data: &Value) -> bool {
        match self {
            Self::Kind { kind } => kind == entry_kind,
            Self::Category { kind, category } => {
                kind == entry_kind && data["category"].as_str() == Some(category)
            }
            Self::Declared => false,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    version: u8,
    tags: BTreeMap<String, Membership>,
}

static COMMON: LazyLock<BTreeMap<String, Membership>> = LazyLock::new(|| {
    let registry: Registry = serde_json::from_str(include_str!(
        "../../../contracts/rules/semantic-tags.v1.json"
    ))
    .expect("valid platform tag registry");
    assert_eq!(registry.version, 1, "unsupported platform tag registry");
    registry.tags
});

pub fn effective_kind(mechanics: &Value) -> Option<&str> {
    if mechanics["weaponData"].is_object() {
        return Some("weapon");
    }
    mechanics["baseKind"]
        .as_str()
        .or_else(|| mechanics["kind"].as_str())
}

pub fn base_data(mechanics: &Value) -> &Value {
    mechanics
        .get("weaponData")
        .or_else(|| mechanics.get("baseData"))
        .unwrap_or(&mechanics["data"])
}

pub fn equipment_has_tag(mechanics: &Value, tag: &str) -> bool {
    let Some(kind) = effective_kind(mechanics) else {
        return false;
    };
    match COMMON.get(tag) {
        Some(membership) if !matches!(membership, Membership::Declared) => {
            membership.matches(kind, base_data(mechanics))
                || mechanics["kind"]
                    .as_str()
                    .is_some_and(|k| membership.matches(k, &mechanics["data"]))
        }
        _ => [&mechanics["data"], base_data(mechanics)]
            .iter()
            .any(|data| {
                data["semanticTags"]
                    .as_array()
                    .is_some_and(|tags| tags.iter().any(|t| t.as_str() == Some(tag)))
            }),
    }
}

pub fn casting_implement(mechanics: &Value) -> bool {
    COMMON
        .keys()
        .filter(|tag| {
            tag.starts_with("grimoria:focus/")
                || tag.as_str() == "grimoria:equipment/component-pouch"
        })
        .any(|tag| equipment_has_tag(mechanics, tag))
}

fn compatible(membership: &Membership, kind: &str, data: &Value) -> bool {
    matches!(membership, Membership::Declared) || membership.matches(kind, data)
}

/// A directly transcribed item has no pack namespace or pinned catalog dependencies.
pub fn valid_unpacked_memberships(kind: &str, data: &Value) -> bool {
    let Some(tags) = data.get("semanticTags") else {
        return true;
    };
    tags.as_array().is_some_and(|tags| {
        tags.iter().all(|v| {
            v.as_str()
                .and_then(|tag| COMMON.get(tag))
                .is_some_and(|membership| compatible(membership, kind, data))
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
        let known = |tag: &str| COMMON.contains_key(tag) || custom.contains(tag);
        if let Some(tags) = entry.data["semanticTags"].as_array() {
            for (i, tag) in tags.iter().filter_map(Value::as_str).enumerate() {
                if !known(tag)
                    || COMMON
                        .get(tag)
                        .is_some_and(|m| !compatible(m, &entry.kind, &entry.data))
                {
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
