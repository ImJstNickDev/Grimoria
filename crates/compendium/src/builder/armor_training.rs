use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{AppliedGrant, Benefit, Catalog, CatalogEntry, Diagnostic, EntryRef};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
enum Category {
    Light,
    Medium,
    Heavy,
    Shield,
}

impl Category {
    fn kind(self) -> &'static str {
        if self == Self::Shield {
            "shield"
        } else {
            "proficiency"
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Policy {
    Revised,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    target: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    version: u8,
    policy: Policy,
    proficiencies: BTreeMap<Category, Target>,
}

impl Definition {
    fn parse(value: &Value) -> Option<Self> {
        let definition: Self = Self::deserialize(value).ok()?;
        (definition.version == 1
            && definition.proficiencies.len() == 4
            && definition.proficiencies.iter().all(|(category, entry)| {
                entry
                    .target
                    .split_once('.')
                    .is_some_and(|(kind, _)| kind == category.kind())
            })
            && definition
                .proficiencies
                .values()
                .map(|link| &link.target)
                .collect::<BTreeSet<_>>()
                .len()
                == 4)
            .then_some(definition)
    }
}

pub(crate) fn valid_definition(data: &Value) -> bool {
    Definition::parse(data).is_some()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Proficiency {
    entry: EntryRef,
    trained: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
enum Status {
    Qualified {
        policy: Policy,
        proficiencies: BTreeMap<Category, Proficiency>,
    },
    Unknown {
        #[serde(skip_serializing_if = "Option::is_none")]
        diagnostic: Option<Diagnostic>,
    },
}

/// A report attested by Builder from the exact initial class and its acquired grants.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ArmorTraining {
    source: EntryRef,
    #[serde(flatten)]
    status: Status,
}

impl ArmorTraining {
    pub fn trained(&self, source: &EntryRef, kind: &str, category: Option<&str>) -> Option<bool> {
        if source != &self.source {
            return None;
        }
        let category = match (kind, category) {
            ("shield", _) => Category::Shield,
            ("armor", Some("light")) => Category::Light,
            ("armor", Some("medium")) => Category::Medium,
            ("armor", Some("heavy")) => Category::Heavy,
            _ => return None,
        };
        match &self.status {
            Status::Qualified { proficiencies, .. } => Some(proficiencies.get(&category)?.trained),
            Status::Unknown { .. } => None,
        }
    }

    pub(super) fn references(&self) -> impl Iterator<Item = &EntryRef> {
        let proficiencies = match &self.status {
            Status::Qualified { proficiencies, .. } => Some(proficiencies.values()),
            Status::Unknown { .. } => None,
        };
        proficiencies
            .into_iter()
            .flatten()
            .map(|entry| &entry.entry)
    }
}

pub(super) fn evaluate(
    catalog: &Catalog<'_>,
    class: &CatalogEntry,
    grants: &[AppliedGrant],
    equivalents: &BTreeMap<EntryRef, EntryRef>,
    transcribed: bool,
) -> Option<ArmorTraining> {
    let data = class.data.get("armorTraining")?;
    let source = class.reference.clone();
    let status = if transcribed {
        Status::Unknown { diagnostic: None }
    } else {
        resolve(catalog, &source, data, grants, equivalents).unwrap_or_else(|| Status::Unknown {
            diagnostic: Some(Diagnostic::new(
                "/classes/0/armorTraining",
                "unresolved_armor_training",
                "Il profilo di addestramento ad armature e scudi non è risolvibile alla revisione selezionata.",
            )),
        })
    };
    Some(ArmorTraining { source, status })
}

fn resolve(
    catalog: &Catalog<'_>,
    source: &EntryRef,
    data: &Value,
    grants: &[AppliedGrant],
    equivalents: &BTreeMap<EntryRef, EntryRef>,
) -> Option<Status> {
    let definition = Definition::parse(data)?;
    let canonical = |entry| equivalents.get(entry).unwrap_or(entry);
    let training: BTreeSet<_> = grants
        .iter()
        .filter_map(|grant| match &grant.benefit {
            Benefit::Proficiency { entry } => Some(canonical(entry)),
            _ => None,
        })
        .collect();
    let mut identities = BTreeSet::new();
    let mut proficiencies = BTreeMap::new();
    for (category, link) in definition.proficiencies {
        let entry = catalog.target(source, &link.target)?;
        let identity = canonical(&entry.reference);
        if entry.kind != category.kind() || !identities.insert(identity) {
            return None;
        }
        proficiencies.insert(
            category,
            Proficiency {
                entry: entry.reference.clone(),
                trained: training.contains(identity),
            },
        );
    }
    Some(Status::Qualified {
        policy: definition.policy,
        proficiencies,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        Relation,
        builder::{AbilityAssignment, AbilityMethod, BuilderInput, OriginRules},
    };

    fn entry(pack: &str, id: &str, data: Value) -> CatalogEntry {
        CatalogEntry {
            reference: EntryRef {
                pack_id: pack.to_owned(),
                pack_version: "2.5.0".to_owned(),
                entry_id: id.to_owned(),
                revision: 42,
            },
            // Deliberately the same display name everywhere.
            name: "Custode".to_owned(),
            kind: id.split_once('.').unwrap().0.to_owned(),
            edition: "2024".to_owned(),
            homebrew: true,
            selectable: true,
            operational: Default::default(),
            data,
            relations: Vec::new(),
            dependencies: BTreeMap::new(),
        }
    }

    fn rows() -> Vec<CatalogEntry> {
        vec![
            entry(
                "homebrew.mist",
                "class.mist.navigator",
                json!({
                    "hitDie":"d8","levels":[{"level":1}],
                    "armorTraining":{"version":1,"policy":"revised","proficiencies":{
                        "light":{"target":"proficiency.mist.cloth"},"medium":{"target":"proficiency.mist.hide"},
                        "heavy":{"target":"proficiency.mist.steel"},"shield":{"target":"shield.mist.ward"}
                    }}
                }),
            ),
            entry(
                "homebrew.mist",
                "class.mist.sentinel",
                json!({
                    "hitDie":"d8","levels":[{"level":1}],
                    "multiclassGrants":[{"kind":"proficiency","entry":{"target":"shield.mist.ward"}}]
                }),
            ),
            entry(
                "homebrew.mist",
                "proficiency.mist.cloth",
                json!({"category":"armor"}),
            ),
            entry(
                "homebrew.mist",
                "proficiency.mist.hide",
                json!({"category":"armor"}),
            ),
            entry(
                "homebrew.mist",
                "proficiency.mist.steel",
                json!({"category":"armor"}),
            ),
            entry("homebrew.mist", "shield.mist.ward", json!({"armorBonus":2})),
            entry(
                "homebrew.coast",
                "class.coast.rider",
                json!({
                    "hitDie":"d8","levels":[{"level":1}],
                    "multiclassGrants":[{"kind":"proficiency","entry":{"target":"shield.coast.plate"}}]
                }),
            ),
            entry(
                "homebrew.coast",
                "shield.coast.plate",
                json!({"armorBonus":2}),
            ),
        ]
    }

    fn build(rows: &[CatalogEntry], classes: &[usize]) -> BuilderInput {
        BuilderInput {
            classes: classes
                .iter()
                .map(|&index| rows[index].reference.clone())
                .collect(),
            abilities: Some(AbilityAssignment {
                method: AbilityMethod::PhysicalRolls,
                scores: ["str", "dex", "con", "int", "wis", "cha"]
                    .map(|key| (key.to_owned(), 12))
                    .into(),
            }),
            equipped: vec![rows[5].reference.clone()],
            origin_rules: OriginRules::Historical,
            ..BuilderInput::default()
        }
    }

    #[test]
    fn exact_primary_controls_draft_shield_ac_and_acquired_multisource_grants() {
        let mut rows = rows();
        for (indexes, expected) in [(vec![0], false), (vec![0, 1], true), (vec![0, 6], false)] {
            let result = super::super::evaluate(&rows, &build(&rows, &indexes));
            let source = &rows[0].reference;
            let profile = result.armor_training.unwrap();
            assert_eq!(profile.trained(source, "shield", None), Some(expected));
            assert_eq!(profile.trained(source, "armor", Some("heavy")), Some(false));
            assert_eq!(
                result.stats.values["armor.class"].value,
                if expected { 13.0 } else { 11.0 }
            );
            assert!(result.references.contains(&rows[4].reference));
        }

        rows[7]
            .dependencies
            .insert("homebrew.mist".to_owned(), "2.5.0".to_owned());
        rows[7].relations.push(Relation {
            kind: "equivalentTo".to_owned(),
            target: "shield.mist.ward".to_owned(),
        });
        let result = super::super::evaluate(&rows, &build(&rows, &[0, 6]));
        let profile = result.armor_training.unwrap();
        assert_eq!(
            profile.trained(&rows[0].reference, "shield", None),
            Some(true)
        );
        assert_eq!(result.stats.values["armor.class"].value, 13.0);
        assert!(
            result
                .stats
                .proficiencies
                .iter()
                .any(|grant| grant.entry.as_ref() == Some(&rows[7].reference))
        );
        assert_eq!(
            serde_json::to_value(&profile).unwrap()["proficiencies"]["shield"]["entry"],
            json!(rows[5].reference)
        );
    }

    #[test]
    fn historical_profile_reports_unknown_for_a_missing_term_and_keeps_old_absence() {
        let mut rows = rows();
        rows.remove(4);
        let input = BuilderInput {
            classes: vec![rows[0].reference.clone()],
            ..BuilderInput::default()
        };
        let historical = super::super::evaluate(&rows, &input);
        let profile = historical.armor_training.unwrap();
        assert_eq!(profile.trained(&rows[0].reference, "shield", None), None);
        let receipt = serde_json::to_value(profile).unwrap();
        assert_eq!(receipt["status"], "unknown");
        assert_eq!(receipt["diagnostic"]["code"], "unresolved_armor_training");
        let source = rows[0].data.as_object_mut().unwrap();
        source.remove("armorTraining");
        let legacy = super::super::evaluate(&rows, &input);
        assert!(legacy.armor_training.is_none());
    }
}
