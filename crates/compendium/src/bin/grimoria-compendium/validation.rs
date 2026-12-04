use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use grimoria_compendium::{
    Pack, ValidationError,
    archive::{MAX_ARCHIVE_BYTES, decode_archive, verify_assets},
    parse_pack, validate_relations, validate_ritual_grants,
};
use serde_json::Value;

use crate::{Diagnostics, adapter::error, read_file, read_json};

pub fn load_pack(path: &Path) -> Result<Pack, Diagnostics> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
    {
        let bytes = read_file(path, MAX_ARCHIVE_BYTES)?;
        Ok(decode_archive(&bytes)?.pack)
    } else {
        parse_json_pack(&read_json(path)?)
    }
}

pub fn parse_json_pack(value: &Value) -> Result<Pack, Diagnostics> {
    let pack = parse_pack(value)?;
    verify_assets(&pack.manifest, &BTreeMap::new()).map_err(|issue| vec![issue])?;
    Ok(pack)
}

pub fn load_dependencies(path: Option<&Path>) -> Result<Vec<Pack>, Diagnostics> {
    let Some(path) = path else {
        return Ok(Vec::new());
    };
    let value = read_json(path)?;
    let Some(values) = value.as_array() else {
        return Err(vec![error(
            "/dependencies",
            "expected_array",
            "Expected a JSON array of canonical packs",
        )]);
    };
    let mut packs = Vec::new();
    let mut diagnostics = Vec::new();
    let mut releases = BTreeSet::new();
    for (index, value) in values.iter().enumerate() {
        match parse_pack(value) {
            Ok(pack) => {
                if releases.insert((pack.manifest.id.clone(), pack.manifest.version.clone())) {
                    packs.push(pack);
                } else {
                    diagnostics.push(error(
                        format!("/dependencies/{index}/manifest"),
                        "duplicate_release",
                        "Dependency inventory contains the same release more than once",
                    ));
                }
            }
            Err(issues) => diagnostics.extend(issues.into_iter().map(|mut issue| {
                issue.path = format!("/dependencies/{index}{}", issue.path);
                issue
            })),
        }
    }
    if diagnostics.is_empty() {
        Ok(packs)
    } else {
        Err(diagnostics)
    }
}

enum Visit<'a> {
    Enter {
        pack: &'a Pack,
        prefix: String,
        requirement: String,
    },
    Leave(&'a str),
}

pub fn validate(pack: &Pack, available: &[Pack]) -> Vec<ValidationError> {
    let releases: BTreeMap<_, _> = available
        .iter()
        .enumerate()
        .map(|(index, pack)| {
            (
                (pack.manifest.id.as_str(), pack.manifest.version.as_str()),
                (index, pack),
            )
        })
        .collect();
    let mut diagnostics = Vec::new();
    let mut selected = BTreeMap::new();
    let mut active = BTreeSet::new();
    let mut pending = vec![Visit::Enter {
        pack,
        prefix: String::new(),
        requirement: String::new(),
    }];

    while let Some(visit) = pending.pop() {
        let (pack, prefix, requirement) = match visit {
            Visit::Enter {
                pack,
                prefix,
                requirement,
            } => (pack, prefix, requirement),
            Visit::Leave(id) => {
                active.remove(id);
                continue;
            }
        };
        let id = pack.manifest.id.as_str();
        let version = pack.manifest.version.as_str();
        if active.contains(id) {
            diagnostics.push(error(
                requirement,
                "dependency_cycle",
                format!("Dependency cycle through {id}"),
            ));
            continue;
        }
        if let Some(selected_version) = selected.get(id) {
            if *selected_version != version {
                diagnostics.push(error(
                    requirement,
                    "incompatible_dependency_versions",
                    format!(
                        "Dependency graph requires both {id} {selected_version} and {id} {version}"
                    ),
                ));
            }
            continue;
        }
        selected.insert(id, version);
        active.insert(id);
        pending.push(Visit::Leave(id));

        let mut external = BTreeMap::new();
        let mut rituals = BTreeSet::new();
        let mut children = Vec::new();
        for (index, dependency) in pack.manifest.dependencies.iter().enumerate() {
            let requirement = format!("{prefix}/manifest/dependencies/{index}");
            let key = (dependency.id.as_str(), dependency.version.as_str());
            let Some(&(provided_index, release)) = releases.get(&key) else {
                diagnostics.push(error(
                    requirement,
                    "missing_dependency",
                    format!(
                        "Release {} {} was not provided",
                        dependency.id, dependency.version
                    ),
                ));
                continue;
            };
            for entry in &release.entries {
                if entry.kind == "spell" && entry.data["ritual"] == true {
                    rituals.insert(entry.id.as_str());
                }
                if external
                    .insert(entry.id.clone(), entry.kind.clone())
                    .is_some()
                {
                    diagnostics.push(error(
                        &requirement,
                        "ambiguous_dependency_entry",
                        format!("More than one dependency provides {}", entry.id),
                    ));
                }
            }
            children.push(Visit::Enter {
                pack: release,
                prefix: format!("/dependencies/{provided_index}"),
                requirement,
            });
        }
        pending.extend(children.into_iter().rev());
        diagnostics.extend(
            validate_relations(pack, &external)
                .into_iter()
                .chain(validate_ritual_grants(pack, &rituals))
                .map(|mut issue| {
                    issue.path = format!("{prefix}{}", issue.path);
                    issue
                }),
        );
    }
    diagnostics
}
