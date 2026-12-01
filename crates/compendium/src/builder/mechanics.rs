use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Catalog, Diagnostic, EntryRef};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub target: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Prerequisite {
    Level { minimum: u8, class: Option<Target> },
    Ability { ability: Ability, minimum: u8 },
    Entry { entry: Target },
    All { conditions: Vec<Prerequisite> },
    Any { conditions: Vec<Prerequisite> },
    Rule { description: String },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ability {
    Str,
    Dex,
    Con,
    Int,
    Wis,
    Cha,
}

impl Ability {
    fn key(self) -> &'static str {
        match self {
            Self::Str => "str",
            Self::Dex => "dex",
            Self::Con => "con",
            Self::Int => "int",
            Self::Wis => "wis",
            Self::Cha => "cha",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Modifier {
    pub stat: String,
    pub operation: ModifierOperation,
    pub value: f64,
    pub unit: Option<String>,
    pub condition: Option<Prerequisite>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModifierOperation {
    Add,
    Set,
    Multiply,
    Minimum,
    Maximum,
    Advantage,
    Disadvantage,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct GamingSet {
    pub from_choice: String,
    pub quantity: u64,
    pub options: Vec<GamingSetOption>,
    pub note: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GamingSetOption {
    pub entry: Target,
    pub proficiency: Target,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Grant {
    GamingSet(GamingSet),
    Entry {
        entry: Target,
        quantity: Option<u64>,
        #[serde(rename = "preparedFor")]
        prepared_for: Option<Target>,
    },
    Proficiency {
        entry: Target,
    },
    Expertise {
        entry: Target,
    },
    WeaponMastery {
        entry: Target,
    },
    Modifier {
        modifier: Modifier,
    },
    Resource {
        entry: Target,
        amount: u64,
    },
    Rule {
        description: String,
    },
}

impl Grant {
    pub(super) fn target(&self) -> Option<&str> {
        match self {
            Self::Entry { entry, .. }
            | Self::Proficiency { entry }
            | Self::Expertise { entry }
            | Self::WeaponMastery { entry }
            | Self::Resource { entry, .. } => Some(&entry.target),
            _ => None,
        }
    }
}

pub(super) struct PredicateContext<'a> {
    pub catalog: &'a Catalog<'a>,
    pub level: u8,
    pub class_levels: &'a BTreeMap<EntryRef, u8>,
    pub abilities: &'a BTreeMap<String, i32>,
    pub acquired: &'a BTreeSet<EntryRef>,
}

impl PredicateContext<'_> {
    pub fn check_values(&self, source: &EntryRef, data: &[Value], path: &str) -> Vec<Diagnostic> {
        data.iter()
            .filter_map(|value| {
                serde_json::from_value::<Prerequisite>(value.clone())
                    .map_err(|_| invalid_rule(path))
                    .and_then(|predicate| self.check(source, &predicate, path))
                    .err()
            })
            .collect()
    }

    pub fn check(
        &self,
        source: &EntryRef,
        prerequisite: &Prerequisite,
        path: &str,
    ) -> Result<(), Diagnostic> {
        let failed = |message: String| Diagnostic::new(path, "prerequisite", message);
        let unavailable = || {
            Diagnostic::new(
                path,
                "reference_unavailable",
                "Un requisito dipende da una voce di catalogo non disponibile.",
            )
        };
        match prerequisite {
            Prerequisite::Level { minimum, class } => {
                if !(1..=20).contains(minimum) {
                    return Err(invalid_rule(path));
                }
                let (level, name) = if let Some(class) = class {
                    let entry = self
                        .catalog
                        .target(source, &class.target)
                        .filter(|entry| entry.kind == "class")
                        .ok_or_else(unavailable)?;
                    (
                        self.class_levels
                            .get(&entry.reference)
                            .copied()
                            .unwrap_or_default(),
                        Some(entry.name.as_str()),
                    )
                } else {
                    (self.level, None)
                };
                if level < *minimum {
                    let label = name.map_or_else(String::new, |name| format!(" in {name}"));
                    return Err(failed(format!("Richiede livello {minimum}{label}.")));
                }
            }
            Prerequisite::Ability { ability, minimum } => {
                if !(1..=30).contains(minimum) {
                    return Err(invalid_rule(path));
                }
                let key = ability.key();
                if self
                    .abilities
                    .get(key)
                    .is_none_or(|score| *score < i32::from(*minimum))
                {
                    return Err(failed(format!(
                        "Richiede {} almeno {minimum}.",
                        key.to_uppercase()
                    )));
                }
            }
            Prerequisite::Entry { entry } => {
                let row = self
                    .catalog
                    .target(source, &entry.target)
                    .ok_or_else(unavailable)?;
                if !self.acquired.contains(&row.reference) {
                    return Err(failed(format!("Richiede {}.", row.name)));
                }
            }
            Prerequisite::All { conditions } | Prerequisite::Any { conditions } => {
                if conditions.is_empty() {
                    return Err(invalid_rule(path));
                }
                let require_all = matches!(prerequisite, Prerequisite::All { .. });
                let results: Vec<_> = conditions
                    .iter()
                    .map(|condition| self.check(source, condition, path))
                    .collect();
                if let Some(invalid) = results.iter().find_map(|result| match result {
                    Err(issue) if issue.code == "invalid_rule" => Some(issue),
                    _ => None,
                }) {
                    return Err(invalid.clone());
                }
                if !require_all && results.iter().any(Result::is_ok) {
                    return Ok(());
                }
                if let Some(hidden) = results.iter().find_map(|result| match result {
                    Err(issue) if issue.code == "reference_unavailable" => Some(issue),
                    _ => None,
                }) {
                    return Err(hidden.clone());
                }
                let mut problems = results.into_iter().filter_map(Result::err);
                if let Some(first) = problems.next() {
                    if require_all {
                        return Err(first);
                    }
                    let summary = std::iter::once(first)
                        .chain(problems)
                        .map(|diagnostic| diagnostic.message)
                        .collect::<Vec<_>>()
                        .join(" ");
                    return Err(failed(format!("Richiede una delle alternative. {summary}")));
                }
            }
            Prerequisite::Rule { .. } => {
                return Err(Diagnostic::new(
                    path,
                    "manual_prerequisite",
                    "Il Dungeon Master deve verificare un prerequisito descrittivo.",
                ));
            }
        }
        Ok(())
    }
}

pub(super) fn values<'a>(row: &'a Value, key: &str) -> &'a [Value] {
    row[key].as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn invalid_rule(path: &str) -> Diagnostic {
    Diagnostic::new(
        path,
        "invalid_rule",
        "La definizione contiene un valore regolamentare incompatibile.",
    )
}
