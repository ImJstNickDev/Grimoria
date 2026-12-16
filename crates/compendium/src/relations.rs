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
                        "feat"
                            | "skill"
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
    let local: BTreeMap<_, _> = pack.entries.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut errors = Vec::new();
    for (index, entry) in pack.entries.iter().enumerate() {
        let mut resolve = |target: &str, path: String| {
            let actual = local
                .get(target)
                .map(|entry| entry.kind.as_str())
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
        let profile = &entry.data["d20Substitution"];
        if profile["kind"] == "increasePool"
            && let Some(base) = profile["source"]["target"]
                .as_str()
                .and_then(|id| local.get(id))
            && (base.data["d20Substitution"]["kind"] != "pool"
                || base.data["d20Substitution"]["count"].as_u64() >= profile["count"].as_u64())
        {
            errors.push(ValidationError::new(
                format!("/entries/{index}/data/d20Substitution/source/target"),
                "invalid_d20_substitution_upgrade",
                "Il privilegio deve aumentare il numero di risultati della riserva indicata.",
            ));
        }
    }
    errors
}

/// A ritual-only grant is linked against the published spell revision during import.
/// Fixed spells and all alternatives in an acquired Builder group must be rituals.
pub fn validate_ritual_grants(
    pack: &Pack,
    external_rituals: &std::collections::BTreeSet<&str>,
) -> Vec<ValidationError> {
    let rituals: std::collections::BTreeSet<_> = pack
        .entries
        .iter()
        .filter(|entry| entry.kind == "spell" && entry.data["ritual"] == true)
        .map(|entry| entry.id.as_str())
        .collect();
    let mut errors = Vec::new();
    for (index, entry) in pack.entries.iter().enumerate() {
        for (i, grant) in entry.data["spellGrants"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if grant["ritualOnly"] != true {
                continue;
            }
            let mut verify = |spell: &str, path: String| {
                if !rituals.contains(spell) && !external_rituals.contains(spell) {
                    errors.push(ValidationError::new(format!("/entries/{index}/data/{path}"), "ritual_required",
                        format!("La concessione rituale richiede un incantesimo con ritual=true nella release dichiarata: {spell}.")));
                }
            };
            if let Some(target) = grant["target"].as_str() {
                verify(target, format!("spellGrants/{i}/target"));
            } else if let Some(selected) = grant["targetChoice"].as_str() {
                for (j, group) in entry.data["choices"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    if group["id"] != selected {
                        continue;
                    }
                    for (k, option) in group["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .enumerate()
                    {
                        if let Some(spell) = option
                            .pointer("/entry/target")
                            .and_then(serde_json::Value::as_str)
                        {
                            verify(spell, format!("choices/{j}/options/{k}/entry/target"));
                        }
                    }
                }
            }
        }
    }
    errors
}
