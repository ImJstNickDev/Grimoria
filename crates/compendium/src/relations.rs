use std::collections::BTreeMap;

use crate::{Entry, Pack, ValidationError, domain_schema};

fn id_kind(id: &str) -> &str {
    id.split_once('.').map_or("", |(kind, _)| kind)
}

pub(crate) fn check_types(entry: &Entry, path: &str) -> Vec<ValidationError> {
    let mut errors = Vec::new();
    for (index, edge) in entry.relations.iter().enumerate() {
        let target_kind = id_kind(&edge.target);
        let path = format!("{path}/relations/{index}");
        if edge.kind == "addToSpellList" && entry.kind != "spell" {
            errors.push(ValidationError::new(
                format!("{path}/kind"),
                "wrong_origin_kind",
                "Only a spell can extend a class spell list.",
            ));
        }
        let allowed = match edge.kind.as_str() {
            "addToSpellList" => target_kind == "class",
            "revisionOf" | "variantOf" => target_kind == entry.kind,
            "equivalentTo" => {
                target_kind == entry.kind
                    && matches!(
                        target_kind,
                        "skill"
                            | "language"
                            | "proficiency"
                            | "weapon"
                            | "armor"
                            | "shield"
                            | "equipment"
                    )
            }
            "grants" | "prerequisite" => {
                domain_schema::KINDS.contains(&target_kind)
                    && !matches!(target_kind, "setting" | "adventure" | "lore")
            }
            "references" => domain_schema::KINDS.contains(&target_kind),
            _ => false,
        };
        if !allowed {
            errors.push(ValidationError::new(
                format!("{path}/target"),
                "wrong_target_kind",
                format!(
                    "Relation '{}' does not accept a target of kind '{target_kind}'.",
                    edge.kind
                ),
            ));
        } else if edge.kind != "references" && edge.target == entry.id {
            errors.push(ValidationError::new(
                format!("{path}/target"),
                "self_relation",
                "This relation must target a distinct entry.",
            ));
        }
    }
    errors
}

/// Resolve every explicit and embedded target. The caller supplies only entries from the
/// exact dependency releases available in the current installation or campaign scope.
pub fn validate_relations(
    pack: &Pack,
    dependency_entries: &BTreeMap<String, String>,
) -> Vec<ValidationError> {
    let local: BTreeMap<_, _> = pack
        .entries
        .iter()
        .map(|e| (e.id.as_str(), e.kind.as_str()))
        .collect();
    let mut errors = Vec::new();
    for (index, entry) in pack.entries.iter().enumerate() {
        let mut resolve = |target: &str, path: String| {
            let actual = local
                .get(target)
                .copied()
                .or_else(|| dependency_entries.get(target).map(String::as_str));
            match actual {
                None => errors.push(ValidationError::new(
                    path,
                    "unresolved_reference",
                    format!(
                        "Entry '{target}' is missing from this pack and its declared dependencies."
                    ),
                )),
                Some(kind) if kind != id_kind(target) => errors.push(ValidationError::new(
                    path,
                    "wrong_target_kind",
                    format!("Resolved entry '{target}' has a different kind than its ID."),
                )),
                _ => {}
            }
        };
        for (relation, edge) in entry.relations.iter().enumerate() {
            resolve(
                &edge.target,
                format!("/entries/{index}/relations/{relation}/target"),
            );
        }
        for (path, target) in domain_schema::references(&entry.data) {
            resolve(&target, format!("/entries/{index}/data{path}"));
        }
    }
    errors
}
