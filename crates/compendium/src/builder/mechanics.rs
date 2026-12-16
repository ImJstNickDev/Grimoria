use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Catalog, CatalogEntry, Diagnostic, EntryRef};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub target: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Prerequisite {
    Level {
        minimum: u8,
        class: Option<Target>,
    },
    Ability {
        ability: Ability,
        minimum: u8,
    },
    Entry {
        entry: Target,
    },
    CastingFeature {
        feature: CastingFeature,
    },
    ClassFeatureChoice {
        class: Target,
        level: u8,
        feature: Target,
        choice: String,
    },
    All {
        conditions: Vec<Prerequisite>,
    },
    Any {
        conditions: Vec<Prerequisite>,
    },
    Rule {
        description: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CastingFeature {
    Spellcasting,
    PactMagic,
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
    pub fn key(self) -> &'static str {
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
pub(super) struct EquipmentFromChoice {
    pub from_choice: String,
    pub quantity: u64,
    pub options: Vec<EquipmentFromChoiceOption>,
    pub note: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EquipmentFromChoiceOption {
    pub entry: Target,
    pub proficiency: Target,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Grant {
    GamingSet(EquipmentFromChoice),
    EquipmentFromProficiency(EquipmentFromChoice),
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
    ProficiencyOrExpertise {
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
        #[serde(rename = "minLevel")]
        min_level: Option<u8>,
        class: Option<Target>,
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
            | Self::ProficiencyOrExpertise { entry }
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
    pub subclasses: &'a BTreeMap<EntryRef, &'a CatalogEntry>,
    pub abilities: &'a BTreeMap<String, i32>,
    pub acquired: &'a BTreeSet<EntryRef>,
    pub proficiency_rules: &'a super::choices::proficiencies::Rules,
}

impl PredicateContext<'_> {
    pub fn check_entry(&self, row: &CatalogEntry, path: &str) -> Vec<Diagnostic> {
        let prerequisites = values(&row.data, "prerequisites");
        if let [value] = prerequisites
            && let Some(predicate) = legacy_class_feature_choice(row)
            && matches!(
                serde_json::from_value::<Prerequisite>(value.clone()),
                Ok(Prerequisite::Rule { .. })
            )
        {
            return self
                .check(&row.reference, &predicate, path)
                .err()
                .into_iter()
                .collect();
        }
        self.check_values(&row.reference, prerequisites, path)
    }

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
                if !self
                    .proficiency_rules
                    .rest_skill_acquired(row, self.level)
                    .unwrap_or_else(|| self.acquired.contains(&row.reference))
                {
                    return Err(failed(format!("Richiede {}.", row.name)));
                }
            }
            Prerequisite::CastingFeature { feature } => {
                let available = self.class_levels.iter().any(|(class, &level)| {
                    self.catalog
                        .get(class)
                        .into_iter()
                        .chain(self.subclasses.get(class).copied())
                        .any(|owner| {
                            super::stats::has_casting_feature(self.catalog, owner, level, *feature)
                        })
                });
                if !available {
                    let name = match feature {
                        CastingFeature::Spellcasting => "Incantesimi",
                        CastingFeature::PactMagic => "Magia del Patto",
                    };
                    return Err(failed(format!("Richiede il privilegio {name}.")));
                }
            }
            Prerequisite::ClassFeatureChoice {
                class,
                level,
                feature,
                choice,
            } => {
                if !(1..=20).contains(level) || !valid_choice_id(choice) {
                    return Err(invalid_rule(path));
                }
                let class = self
                    .catalog
                    .target(source, &class.target)
                    .filter(|row| row.kind == "class")
                    .ok_or_else(unavailable)?;
                let feature = self
                    .catalog
                    .target(source, &feature.target)
                    .filter(|row| row.kind == "feature")
                    .ok_or_else(unavailable)?;
                let class_key = class.reference.key();
                let group = format!("{class_key}/levels/{class_key}/{level}/{choice}");
                // Preview uses the group scope. A selected option queues its entry one segment deeper.
                let within_group = path == group
                    || path
                        .strip_prefix(&group)
                        .and_then(|tail| tail.strip_prefix('/'))
                        .is_some_and(|option| !option.is_empty() && !option.contains('/'));
                if !within_group
                    || self.class_levels.get(&class.reference) != Some(level)
                    || !self.acquired.contains(&feature.reference)
                {
                    return Err(failed(format!(
                        "Disponibile nella scelta del privilegio {} di {} al livello {level}.",
                        feature.name, class.name
                    )));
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

fn valid_choice_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    bytes.next().is_some_and(|first| first.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn legacy_class_feature_choice(row: &CatalogEntry) -> Option<Prerequisite> {
    let reference = &row.reference;
    // These immutable imports used a single descriptive predicate for these class choices.
    if row.kind != "feat"
        || row.homebrew
        || reference.pack_id != "official.phb-2024"
        || !(reference.legacy_revision() == Some(3)
            || matches!(
                (reference.pack_version.as_str(), reference.revision),
                ("1.0.0" | "1.1.0", 1) | ("1.2.0", 2)
            ))
    {
        return None;
    }
    let (class, feature) = match (reference.entry_id.as_str(), row.data["category"].as_str()) {
        ("feat.phb-2024.druidic-warrior", Some("FS:R")) => (
            "class.phb-2024.ranger",
            "feature.phb-2024.classfeature-ranger-xphb-2-fighting-style",
        ),
        ("feat.phb-2024.blessed-warrior", Some("FS:P")) => (
            "class.phb-2024.paladin",
            "feature.phb-2024.classfeature-paladin-xphb-2-fighting-style",
        ),
        _ => return None,
    };
    Some(Prerequisite::ClassFeatureChoice {
        class: Target {
            target: class.into(),
        },
        level: 2,
        feature: Target {
            target: feature.into(),
        },
        choice: "fighting-style-1".into(),
    })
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
