use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use grimoria_compendium::{Entry, Pack, ValidationError};
use serde::{Deserialize, Serialize};

use crate::{Diagnostics, adapter::error, read_json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    source: String,
    available: bool,
    #[serde(default)]
    categories: Vec<String>,
    entries: Vec<Expected>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Expected {
    id: String,
    kind: String,
    languages: Vec<String>,
    #[serde(default)]
    disposition: Disposition,
    note: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Disposition {
    #[default]
    Required,
    Unsupported,
    Manual,
}

#[derive(Serialize)]
pub struct Report<'a> {
    source: &'a str,
    status: Status,
    release: Option<Release<'a>>,
    categories: Vec<CategoryCoverage<'a>>,
    entries: Vec<EntryCoverage<'a>>,
    diagnostics: Vec<ValidationError>,
}

#[derive(Serialize)]
struct Release<'a> {
    id: &'a str,
    version: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Complete,
    SourceUnavailable,
    Incomplete,
}

#[derive(Default, Serialize)]
struct CategoryCoverage<'a> {
    kind: &'a str,
    expected: usize,
    converted: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EntryCoverage<'a> {
    id: &'a str,
    kind: &'a str,
    statuses: Vec<&'static str>,
    missing_languages: Vec<&'a str>,
    note: Option<&'a str>,
}

impl Inventory {
    pub fn load(path: &Path) -> Result<Self, Diagnostics> {
        let inventory: Self = serde_json::from_value(read_json(path)?)
            .map_err(|issue| vec![error("", "invalid_inventory", issue.to_string())])?;
        let mut diagnostics = Vec::new();
        if inventory.source.is_empty() {
            diagnostics.push(error(
                "/source",
                "invalid_inventory",
                "Expected a source ID",
            ));
        }
        let mut identifiers = BTreeSet::new();
        for (index, entry) in inventory.entries.iter().enumerate() {
            let prefix = format!("{}.{}.", entry.kind, inventory.source);
            if entry.kind.is_empty()
                || !entry
                    .id
                    .strip_prefix(&prefix)
                    .is_some_and(|slug| !slug.is_empty())
                || !identifiers.insert(entry.id.as_str())
            {
                diagnostics.push(error(
                    format!("/entries/{index}/id"),
                    "invalid_inventory",
                    "Expected a unique entry ID within the inventory source and category",
                ));
            }
            if entry.languages.iter().any(String::is_empty)
                || entry.languages.iter().collect::<BTreeSet<_>>().len() != entry.languages.len()
            {
                diagnostics.push(error(
                    format!("/entries/{index}/languages"),
                    "invalid_inventory",
                    "Expected distinct non-empty language codes",
                ));
            }
        }
        if diagnostics.is_empty() {
            Ok(inventory)
        } else {
            Err(diagnostics)
        }
    }

    pub fn available(&self) -> bool {
        self.available
    }

    pub fn compare<'a>(
        &'a self,
        pack: Option<&'a Pack>,
        mut diagnostics: Diagnostics,
    ) -> Report<'a> {
        if !self.available {
            return Report {
                source: &self.source,
                status: Status::SourceUnavailable,
                release: None,
                categories: Vec::new(),
                entries: Vec::new(),
                diagnostics,
            };
        }
        if self.entries.is_empty() {
            diagnostics.push(error(
                "/entries",
                "empty_inventory",
                "No expected entries were inventoried",
            ));
        }
        if pack.is_some_and(|pack| {
            !pack
                .manifest
                .sources
                .iter()
                .any(|source| source.id == self.source)
        }) {
            diagnostics.push(error(
                "/manifest/sources",
                "source_mismatch",
                "The pack does not declare the inventory source",
            ));
        }

        let mut converted: BTreeMap<_, _> = pack
            .into_iter()
            .flat_map(|pack| &pack.entries)
            .filter(|entry| entry.source == self.source)
            .map(|entry| (entry.id.as_str(), entry))
            .collect();

        let mut categories = BTreeMap::new();
        for kind in &self.categories {
            category(&mut categories, kind);
        }
        let mut entries: Vec<_> = self
            .entries
            .iter()
            .map(|expected| {
                category(&mut categories, &expected.kind).expected += 1;
                let actual = converted.remove(expected.id.as_str());
                if let Some(actual) = actual {
                    category(&mut categories, &actual.kind).converted += 1;
                }
                compare_entry(expected, actual)
            })
            .collect();

        for (id, actual) in converted {
            category(&mut categories, &actual.kind).converted += 1;
            entries.push(EntryCoverage {
                id,
                kind: &actual.kind,
                statuses: vec!["unexpected_entry"],
                missing_languages: Vec::new(),
                note: None,
            });
        }
        for coverage in categories.values() {
            if coverage.expected == 0 && coverage.converted == 0 {
                diagnostics.push(error(
                    "/categories",
                    "empty_category",
                    format!("No expected entries in category {}", coverage.kind),
                ));
            }
        }
        entries.sort_by_key(|entry| entry.id);
        let complete =
            diagnostics.is_empty() && entries.iter().all(|entry| entry.statuses == ["complete"]);
        Report {
            source: &self.source,
            status: if complete {
                Status::Complete
            } else {
                Status::Incomplete
            },
            release: pack.map(|pack| Release {
                id: &pack.manifest.id,
                version: &pack.manifest.version,
            }),
            categories: categories.into_values().collect(),
            entries,
            diagnostics,
        }
    }
}

impl Report<'_> {
    pub fn is_complete(&self) -> bool {
        matches!(self.status, Status::Complete)
    }
}

fn category<'a, 'map>(
    categories: &'map mut BTreeMap<&'a str, CategoryCoverage<'a>>,
    kind: &'a str,
) -> &'map mut CategoryCoverage<'a> {
    categories.entry(kind).or_insert_with(|| CategoryCoverage {
        kind,
        ..CategoryCoverage::default()
    })
}

fn compare_entry<'a>(expected: &'a Expected, actual: Option<&Entry>) -> EntryCoverage<'a> {
    let mut statuses = Vec::new();
    match expected.disposition {
        Disposition::Unsupported => statuses.push("unsupported_entry"),
        Disposition::Manual => statuses.push("manual_review"),
        Disposition::Required if actual.is_none() => statuses.push("missing_entry"),
        Disposition::Required => {}
    }
    let missing_languages = if let Some(actual) = actual {
        let missing: Vec<_> = expected
            .languages
            .iter()
            .map(String::as_str)
            .filter(|language| !actual.translations.contains_key(*language))
            .collect();
        if !missing.is_empty() {
            statuses.push("missing_translation");
        }
        missing
    } else {
        Vec::new()
    };
    if statuses.is_empty() {
        statuses.push("complete");
    }
    EntryCoverage {
        id: &expected.id,
        kind: &expected.kind,
        statuses,
        missing_languages,
        note: expected.note.as_deref(),
    }
}
