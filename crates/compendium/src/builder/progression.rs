use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Catalog, CatalogEntry, EntryRef, stats};

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LevelStep {
    pub level: u8,
    pub class: EntryRef,
    pub class_level: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_die: Option<u8>,
}

pub(crate) fn plan(catalog: &Catalog<'_>, classes: &[EntryRef]) -> Vec<LevelStep> {
    let mut class_levels = BTreeMap::new();
    classes
        .iter()
        .take(20)
        .enumerate()
        .map(|(index, reference)| {
            let class = catalog.get(reference).filter(|entry| entry.kind == "class");
            let class_level = if class.is_some() {
                let count = class_levels.entry(reference).or_insert(0);
                *count += 1;
                *count
            } else {
                0
            };
            LevelStep {
                level: index as u8 + 1,
                class: reference.clone(),
                class_level,
                hit_die: class.and_then(stats::hit_die),
            }
        })
        .collect()
}

fn rows(entry: &CatalogEntry) -> impl Iterator<Item = &Value> {
    entry.data["levels"].as_array().into_iter().flatten()
}

pub(crate) fn level_records(entry: &CatalogEntry, class_level: u8) -> Option<&Value> {
    rows(entry).find(|row| row["level"].as_u64() == Some(class_level.into()))
}

pub(super) fn level_grant_path(entry: &CatalogEntry, record: &Value) -> Option<String> {
    rows(entry)
        .position(|row| std::ptr::eq(row, record))
        .map(|index| format!("/levels/{index}/grants"))
}

pub(super) fn class_level_scope(class: &CatalogEntry, level: u8) -> String {
    format!("levels/{}/{}", class.reference.key(), level)
}

const SUBCLASS_CHOICE: &str = "subclass";

pub(super) fn subclass_choice_key(class: &CatalogEntry, level: u8) -> String {
    format!(
        "{}/{}/{SUBCLASS_CHOICE}",
        class.reference.key(),
        class_level_scope(class, level)
    )
}

pub(crate) fn first_level(
    class: &CatalogEntry,
    record: Option<&Value>,
    first_character_level: bool,
) -> Value {
    if first_character_level {
        return record.cloned().unwrap_or_else(|| json!({"level": 1}));
    }

    let mut record = record
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    record.insert("level".into(), json!(1));
    // Alternate feat options belong to the original group, not multiclass starting choices.
    record.remove("featChoices");
    for (field, multiclass_field) in [
        ("grants", "multiclassGrants"),
        ("choices", "multiclassChoices"),
    ] {
        record.remove(field);
        if let Some(value) = class.data.get(multiclass_field) {
            record.insert(field.into(), value.clone());
        }
    }
    Value::Object(record)
}

pub(crate) fn multiclass_prerequisites(class: &CatalogEntry) -> &[Value] {
    class
        .data
        .get("multiclassPrerequisites")
        .or_else(|| class.data.get("prerequisites"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn declared_subclass_level(class: &CatalogEntry) -> Option<u8> {
    rows(class)
        .find(|row| {
            row["subclasses"]
                .as_array()
                .is_some_and(|subclasses| !subclasses.is_empty())
        })?
        .get("level")?
        .as_u64()
        .and_then(|level| level.try_into().ok())
}

fn subclass_activation_level(class: &CatalogEntry, subclass: &CatalogEntry) -> Option<u8> {
    declared_subclass_level(class).or_else(|| {
        let level = rows(subclass).next()?["level"].as_u64()?;
        level.try_into().ok()
    })
}

pub(crate) fn subclass_level_records(
    subclass: &CatalogEntry,
    class_level: u8,
    newly_selected: bool,
) -> impl Iterator<Item = &Value> {
    let class_level = u64::from(class_level);
    rows(subclass).filter(move |row| {
        row["level"]
            .as_u64()
            .is_some_and(|level| level == class_level || (newly_selected && level < class_level))
    })
}

pub(super) fn subclasses<'a>(
    catalog: &'a Catalog<'a>,
    class: &'a CatalogEntry,
) -> impl Iterator<Item = (&'a CatalogEntry, u8)> + 'a {
    catalog.entries().filter_map(move |entry| {
        if entry.kind != "subclass"
            || entry.data["parent"]["target"]
                .as_str()
                .and_then(|parent| catalog.target(&entry.reference, parent))
                .is_none_or(|parent| parent.reference != class.reference)
        {
            return None;
        }
        subclass_activation_level(class, entry).map(|level| (entry, level))
    })
}

pub(crate) fn subclass_unlock_levels(catalog: &Catalog<'_>, class: &CatalogEntry) -> Vec<u8> {
    if let Some(level) = declared_subclass_level(class) {
        return vec![level];
    }
    let mut levels: Vec<_> = subclasses(catalog, class)
        .filter_map(|(entry, level)| entry.selectable.then_some(level))
        .collect();
    levels.sort_unstable();
    levels.dedup();
    levels
}

pub(crate) fn subclass_choice(
    catalog: &Catalog<'_>,
    class: &CatalogEntry,
    class_level: u8,
) -> Option<Value> {
    let options = subclasses(catalog, class)
        .filter(|(_, level)| *level == class_level)
        .map(|(entry, _)| {
            json!({
                "id": entry.reference.key(),
                "entry": {"target": entry.reference.entry_id},
                "resolvedEntry": entry.reference,
            })
        })
        .collect::<Vec<_>>();
    if options.is_empty() && declared_subclass_level(class) != Some(class_level) {
        return None;
    }
    Some(json!({
        "id": SUBCLASS_CHOICE,
        "label": "Sottoclasse",
        "step": "class",
        "min": 1,
        "max": 1,
        "dynamic": true,
        "options": options,
    }))
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReplacementInput {
    pub choice_id: String,
    pub old_option: String,
    pub new_option: String,
}

pub(crate) fn replacement_option<'a>(
    declaration: &'a Value,
    old: &CatalogEntry,
    new_option: &str,
) -> Option<&'a Value> {
    let kind = declaration["kind"].as_str()?;
    if !matches!(kind, "feat" | "spell") || old.kind != kind {
        return None;
    }
    declaration["options"].as_array()?.iter().find(|option| {
        option["id"].as_str() == Some(new_option)
            && option["entry"]["target"].as_str().is_some_and(|target| {
                target != old.reference.entry_id
                    && target
                        .split_once('.')
                        .is_some_and(|(prefix, _)| prefix == kind)
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::{AbilityAssignment, AbilityMethod, Benefit, BuilderInput, evaluate};
    use crate::domain_schema;

    #[test]
    fn multiclass_level_keeps_features_without_repeating_initial_gear_or_choices() {
        let entry = CatalogEntry {
            reference: EntryRef {
                pack_id: "lantern".into(),
                pack_version: "1.0.0".into(),
                entry_id: "class.lantern.keeper".into(),
                revision: 1,
            },
            kind: "class".into(),
            name: "Keeper".into(),
            edition: "system".into(),
            data: json!({
                "multiclassGrants": [
                    {"kind": "proficiency", "entry": {"target": "skill.lantern.navigate"}}
                ],
                "levels": [{
                    "level": 1,
                    "features": [{"target": "feature.lantern.fold"}],
                    "grants": [{"kind": "entry", "entry": {"target": "item.lantern.map"}}],
                    "choices": [{"id": "starting-equipment"}]
                }]
            }),
            relations: Vec::new(),
            dependencies: BTreeMap::new(),
            homebrew: false,
            selectable: true,
            operational: Default::default(),
        };
        let row = level_records(&entry, 1);
        let original = first_level(&entry, row, true);
        assert_eq!(original["choices"][0]["id"], "starting-equipment");
        let multiclass = first_level(&entry, row, false);
        assert!(multiclass["choices"].is_null());
        assert_eq!(
            multiclass["grants"][0]["entry"]["target"],
            "skill.lantern.navigate"
        );
        assert_eq!(multiclass["features"][0]["target"], "feature.lantern.fold");
    }

    fn entry(pack: &str, id: &str, data: Value) -> CatalogEntry {
        CatalogEntry {
            reference: EntryRef {
                pack_id: pack.into(),
                pack_version: "1.0.0".into(),
                entry_id: id.into(),
                revision: 1,
            },
            kind: id.split_once('.').unwrap().0.into(),
            name: id.into(),
            edition: "system".into(),
            data,
            relations: Vec::new(),
            dependencies: BTreeMap::new(),
            homebrew: false,
            selectable: true,
            operational: Default::default(),
        }
    }

    #[test]
    fn interleaved_levels_keep_separate_class_counts_and_sparse_records() {
        let keeper = entry(
            "lantern",
            "class.lantern.keeper",
            json!({"hitDie": "d8", "levels": [{"level": 1}, {"level": 5}]}),
        );
        let mapper = entry(
            "lantern",
            "class.lantern.mapper",
            json!({"hitDie": "d6", "levels": [{"level": 1}]}),
        );
        let history = [
            &keeper, &keeper, &mapper, &keeper, &mapper, &keeper, &keeper,
        ]
        .map(|entry| entry.reference.clone());
        let entries = [keeper.clone(), mapper];
        let catalog = Catalog::new(&entries);
        let steps = plan(&catalog, &history);
        let level_pairs: Vec<_> = steps
            .iter()
            .map(|step| (step.level, step.class_level))
            .collect();
        assert_eq!(
            level_pairs,
            [(1, 1), (2, 2), (3, 1), (4, 3), (5, 2), (6, 4), (7, 5)]
        );
        assert_eq!(serde_json::to_value(&steps[0]).unwrap()["hitDie"], 8);
        assert_eq!(serde_json::to_value(&steps[2]).unwrap()["hitDie"], 6);
        assert!(level_records(&keeper, steps[1].class_level).is_none());
        assert_eq!(
            level_records(&keeper, steps[6].class_level).unwrap()["level"],
            5
        );
    }

    #[test]
    fn supplemental_subclass_unlocks_at_parent_slot_and_applies_earlier_rows_once() {
        let keeper = entry(
            "lantern",
            "class.lantern.keeper",
            json!({"levels": [{"level": 3, "subclasses": [{"target": "subclass.lantern.indexer"}]}]}),
        );
        let indexer = entry(
            "lantern",
            "subclass.lantern.indexer",
            json!({"parent": {"target": "class.lantern.keeper"}, "levels": [{"level": 3}]}),
        );
        let mut reader = entry(
            "ledger",
            "subclass.ledger.reader",
            json!({"parent": {"target": "class.lantern.keeper"}, "levels": [{"level": 1}, {"level": 2}, {"level": 4}]}),
        );
        reader.dependencies.insert("lantern".into(), "1.0.0".into());
        let entries = [keeper.clone(), indexer, reader.clone()];
        let catalog = Catalog::new(&entries);
        assert!(subclass_choice(&catalog, &keeper, 1).is_none());
        let choice = subclass_choice(&catalog, &keeper, 3).unwrap();
        let target_ids: Vec<_> = choice["options"]
            .as_array()
            .unwrap()
            .iter()
            .map(|option| option["resolvedEntry"]["entryId"].as_str().unwrap())
            .collect();
        assert_eq!(
            target_ids,
            ["subclass.lantern.indexer", "subclass.ledger.reader"]
        );
        let received: Vec<_> = subclass_level_records(&reader, 3, true)
            .map(|row| row["level"].as_u64().unwrap())
            .collect();
        assert_eq!(received, [1, 2]);
        let received: Vec<_> = subclass_level_records(&reader, 4, false)
            .map(|row| row["level"].as_u64().unwrap())
            .collect();
        assert_eq!(received, [4]);
    }

    #[test]
    fn declared_subclass_slot_remains_required_when_no_subclass_is_authorized() {
        let keeper = entry(
            "lantern",
            "class.lantern.keeper",
            json!({"levels": [{"level": 3, "subclasses": [{"target": "subclass.lantern.indexer"}]}]}),
        );
        let input = BuilderInput {
            classes: vec![keeper.reference.clone(); 3],
            ..Default::default()
        };
        let result = evaluate(&[keeper], &input);
        assert_eq!(result.subclass_unlocks[0].class_levels, [3]);
        let group = result
            .choices
            .iter()
            .find(|choice| choice.subclass)
            .unwrap();
        assert!(group.subclass);
        assert!(group.options.is_empty());
        assert_eq!(group.min, 1);
        assert!(
            result
                .issues
                .iter()
                .any(|issue| { issue.path == group.id && issue.code == "subclass_unavailable" })
        );
    }

    #[test]
    fn multiclass_subclass_groups_keep_independent_saved_choices() {
        let keeper = entry(
            "lantern",
            "class.lantern.keeper",
            json!({"levels": [{"level": 2, "subclasses": [{"target": "subclass.lantern.indexer"}]}]}),
        );
        let indexer = entry(
            "lantern",
            "subclass.lantern.indexer",
            json!({"parent": {"target": "class.lantern.keeper"}, "levels": [{"level": 2}]}),
        );
        let mapper = entry(
            "lantern",
            "class.lantern.mapper",
            json!({"levels": [{"level": 2, "subclasses": [{"target": "subclass.lantern.reader"}]}]}),
        );
        let reader = entry(
            "lantern",
            "subclass.lantern.reader",
            json!({"parent": {"target": "class.lantern.mapper"}, "levels": [{"level": 2}]}),
        );
        let keeper_id = format!(
            "{}/levels/{}/2/subclass",
            keeper.reference.key(),
            keeper.reference.key()
        );
        let mapper_id = format!(
            "{}/levels/{}/2/subclass",
            mapper.reference.key(),
            mapper.reference.key()
        );
        let mut input = BuilderInput {
            classes: [&keeper, &mapper, &keeper, &mapper]
                .map(|row| row.reference.clone())
                .into(),
            choices: BTreeMap::from([(keeper_id.clone(), vec![indexer.reference.key()])]),
            ..Default::default()
        };
        let entries = [keeper, indexer, mapper, reader];
        let result = evaluate(&entries, &input);
        assert_eq!(
            result
                .choices
                .iter()
                .filter(|choice| choice.subclass)
                .count(),
            2
        );
        assert!(result.retained_choices.contains_key(&keeper_id));
        assert!(result.issues.iter().any(|issue| issue.path == mapper_id));

        input.classes.pop();
        let reduced = evaluate(&entries, &input);
        assert_eq!(
            reduced
                .choices
                .iter()
                .filter(|choice| choice.subclass)
                .count(),
            1
        );
        assert!(reduced.retained_choices.contains_key(&keeper_id));
    }

    #[test]
    fn subclass_unlock_preview_resolves_the_selected_class_release() {
        let modern = entry(
            "lantern",
            "class.lantern.keeper",
            json!({"levels": [{"level": 3, "subclasses": [{"target": "subclass.lantern.indexer"}]}]}),
        );
        let mut previous = modern.clone();
        previous.reference.pack_version = "0.1.0".into();
        previous.data = json!({"levels": [{"level": 1}]});
        previous.selectable = false;
        let current = entry(
            "lantern",
            "subclass.lantern.indexer",
            json!({"parent": {"target": "class.lantern.keeper"}, "levels": [{"level": 3}]}),
        );
        let mut historic = current.clone();
        historic.reference.pack_version = "0.1.0".into();
        historic.data["levels"] = json!([{"level": 1}]);
        historic.selectable = false;
        let entries = [previous, modern.clone(), current, historic];
        let input = BuilderInput {
            classes: vec![modern.reference.clone()],
            ..Default::default()
        };
        let result = evaluate(&entries, &input);
        assert_eq!(result.subclass_unlocks.len(), 1);
        assert_eq!(result.subclass_unlocks[0].class, modern.reference);
        assert_eq!(result.subclass_unlocks[0].class_levels, [3]);
        assert!(
            result
                .choices
                .iter()
                .all(|choice| !choice.id.ends_with("/subclass"))
        );
    }

    #[test]
    fn replacement_requires_a_different_entry_of_the_declared_kind() {
        let old = entry("lantern", "feat.lantern.fold", json!({}));
        let declaration = json!({
            "kind": "feat",
            "options": [
                {"id": "keep-fold", "entry": {"target": "feat.lantern.fold"}},
                {"id": "spell", "entry": {"target": "spell.lantern.fold"}},
                {"id": "choose-map", "entry": {"target": "feat.lantern.map"}}
            ]
        });
        assert!(replacement_option(&declaration, &old, "keep-fold").is_none());
        assert!(replacement_option(&declaration, &old, "spell").is_none());
        assert_eq!(
            replacement_option(&declaration, &old, "choose-map").unwrap()["entry"]["target"],
            "feat.lantern.map"
        );
    }

    #[test]
    fn permitted_replacement_recalculates_grants_and_keeps_unrelated_choices() {
        let rows = [
            entry(
                "lantern",
                "class.lantern.keeper",
                json!({"hitDie": "d8", "levels": [
                    {"level": 1, "choices": [{
                        "id": "training", "min": 2, "max": 2, "options": [
                            {"id": "fold", "entry": {"target": "feat.lantern.fold"}},
                            {"id": "read", "entry": {"target": "feat.lantern.read"}}
                        ]
                    }]},
                    {"level": 2, "replacements": [{
                        "id": "renew", "kind": "feat", "options": [
                            {"id": "index", "entry": {"target": "feat.lantern.index"}}
                        ]
                    }]}
                ]}),
            ),
            entry("lantern", "species.lantern.traveler", json!({})),
            entry("lantern", "background.lantern.clerk", json!({})),
            entry(
                "lantern",
                "feat.lantern.fold",
                json!({"grants": [{"kind": "entry", "entry": {"target": "trait.lantern.corner"}}]}),
            ),
            entry("lantern", "feat.lantern.read", json!({})),
            entry("lantern", "feat.lantern.index", json!({})),
            entry("lantern", "trait.lantern.corner", json!({})),
        ];
        let mut input = BuilderInput {
            species: Some(rows[1].reference.clone()),
            background: Some(rows[2].reference.clone()),
            classes: vec![rows[0].reference.clone(); 2],
            abilities: Some(AbilityAssignment {
                method: AbilityMethod::StandardArray,
                scores: [
                    ("str", 15),
                    ("dex", 14),
                    ("con", 13),
                    ("int", 12),
                    ("wis", 10),
                    ("cha", 8),
                ]
                .into_iter()
                .map(|(key, score)| (key.to_owned(), score))
                .collect(),
            }),
            ..Default::default()
        };
        let start = evaluate(&rows, &input);
        let group = start
            .choices
            .iter()
            .find(|group| group.label == "training")
            .unwrap();
        input
            .choices
            .insert(group.id.clone(), vec!["fold".into(), "read".into()]);
        let original = evaluate(&rows, &input);
        assert!(original.complete, "{:?}", original.issues);
        let replacement = original.replacements.first().unwrap();
        input.replacements.insert(
            replacement.id.clone(),
            ReplacementInput {
                choice_id: group.id.clone(),
                old_option: "fold".into(),
                new_option: "index".into(),
            },
        );
        let revised = evaluate(&rows, &input);
        assert!(revised.complete, "{:?}", revised.issues);
        assert_eq!(revised.applied_replacements.len(), 1);
        assert_eq!(revised.applied_replacements[0].removed, rows[3].reference);
        assert_eq!(revised.applied_replacements[0].acquired, rows[5].reference);
        assert!(
            revised.retained_choices[&group.id]
                .iter()
                .any(|id| id == "read")
        );
        let entry_grants: Vec<_> = revised
            .grants
            .iter()
            .filter_map(|grant| match &grant.benefit {
                Benefit::Entry { entry, .. } => Some(entry.entry_id.as_str()),
                _ => None,
            })
            .collect();
        assert!(entry_grants.contains(&"feat.lantern.read"));
        assert!(entry_grants.contains(&"feat.lantern.index"));
        assert!(!entry_grants.contains(&"trait.lantern.corner"));
        assert!(!entry_grants.contains(&"feat.lantern.fold"));
    }

    #[test]
    fn replacement_schema_checks_kind_and_unique_declaration_id() {
        let choice = json!({
            "id": "renew",
            "kind": "feat",
            "options": [{"id": "fold", "entry": {"target": "feat.lantern.fold"}}]
        });
        let valid = json!({"levels": [{"level": 7, "replacements": [choice]}]});
        assert!(domain_schema::validate_data("class", &valid, "").is_empty());

        let mut wrong_kind = valid.clone();
        wrong_kind["levels"][0]["replacements"][0]["kind"] = json!("spell");
        assert!(!domain_schema::validate_data("class", &wrong_kind, "").is_empty());

        let duplicate = json!({"levels": [{"level": 7, "replacements": [choice, choice]}]});
        let errors = domain_schema::validate_data("class", &duplicate, "");
        assert!(
            errors
                .iter()
                .any(|error| error.path == "/levels/0/replacements/1/id")
        );
    }
}
