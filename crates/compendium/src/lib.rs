//! Shared Content Pack v1 model, offline validation and archive reader.

pub mod archive;
pub mod builder;
pub mod creature_stats;
pub mod domain_schema;
pub mod encounter_scene;
pub mod hit_points;
pub mod legacy;
pub mod magic;
mod model;
pub mod physical_lookup;
mod price_numbers;
mod relations;
pub mod rests;
pub mod rules;
pub mod semantic;
pub mod summons;

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry as MapEntry};
use std::sync::LazyLock;

pub use model::*;
pub use relations::{validate_relations, validate_ritual_grants};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MANIFEST_SCHEMA: &str =
    include_str!("../../../contracts/compendium/manifest.schema.json");
pub const ENVELOPE_SCHEMA: &str =
    include_str!("../../../contracts/compendium/envelope.schema.json");
pub const PACK_SCHEMA: &str = include_str!("../../../contracts/compendium/pack.schema.json");

static ENVELOPE_VALIDATOR: LazyLock<jsonschema::Validator> = LazyLock::new(|| {
    let manifest: Value = serde_json::from_str(MANIFEST_SCHEMA).expect("bundled manifest schema");
    let envelope: Value = serde_json::from_str(ENVELOPE_SCHEMA).expect("bundled envelope schema");
    let registry = jsonschema::Registry::new()
        .add(manifest["$id"].as_str().unwrap(), &manifest)
        .expect("manifest resource")
        .prepare()
        .expect("offline schema registry");
    jsonschema::options()
        .with_registry(&registry)
        .build(&envelope)
        .expect("valid bundled envelope")
});

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct ValidationError {
    /// Canonical JSON uses an RFC 6901 pointer, with the empty string for its root.
    /// Archive diagnostics identify the container or its affected member by name.
    pub path: String,
    pub code: String,
    pub message: String,
}

impl ValidationError {
    pub fn new(
        path: impl Into<String>,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            path: path.into(),
            code: code.into(),
            message: message.into(),
        }
    }
}

fn pointer_component(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// Verify that all JSON strings can be represented in PostgreSQL text and JSONB.
pub fn check_text_encoding(value: &Value) -> Result<(), ValidationError> {
    // Build a pointer only on the invalid branch, keeping the successful scan allocation-free.
    fn locate(value: &Value) -> Option<String> {
        match value {
            Value::String(text) if text.contains('\0') => Some(String::new()),
            Value::Object(object) => object.iter().find_map(|(key, child)| {
                if key.contains('\0') {
                    Some(String::new())
                } else {
                    locate(child).map(|path| format!("/{}{path}", pointer_component(key)))
                }
            }),
            Value::Array(values) => values
                .iter()
                .enumerate()
                .find_map(|(index, child)| locate(child).map(|path| format!("/{index}{path}"))),
            _ => None,
        }
    }
    match locate(value) {
        Some(path) => Err(ValidationError::new(
            path,
            "invalid_text",
            "Text and property names cannot contain U+0000.",
        )),
        None => Ok(()),
    }
}

/// Check the common envelope, category data and locally verifiable invariants.
/// Installation must also resolve references against the exact declared dependency releases.
pub fn parse_pack(value: &Value) -> Result<Pack, Vec<ValidationError>> {
    check_text_encoding(value).map_err(|error| vec![error])?;
    if let Some(version) = value
        .pointer("/manifest/schemaVersion")
        .and_then(Value::as_u64)
        && version != 1
    {
        return Err(vec![ValidationError::new(
            "/manifest/schemaVersion",
            "unsupported_schema_version",
            format!(
                "Unsupported content schema version {version}. This installation supports version 1."
            ),
        )]);
    }
    let errors: Vec<_> = ENVELOPE_VALIDATOR
        .iter_errors(value)
        .map(|error| {
            let path = error.instance_path().as_str();
            if let jsonschema::error::ValidationErrorKind::Required {
                property: Value::String(key),
            } = error.kind()
            {
                return ValidationError::new(
                    format!("{path}/{}", pointer_component(key)),
                    "invalid_schema",
                    error.masked().to_string(),
                );
            }
            if path == "/manifest/version"
                || (path.starts_with("/manifest/dependencies/") && path.ends_with("/version"))
            {
                return ValidationError::new(
                    path,
                    "invalid_version",
                    "Expected an exact semantic version, for example 1.0.0.",
                );
            }
            ValidationError::new(path, "invalid_schema", error.masked().to_string())
        })
        .collect();
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut pack: Pack = serde_path_to_error::deserialize(value).map_err(|error| {
        use serde_path_to_error::Segment;
        let mut path = String::new();
        for part in error.path() {
            path.push('/');
            path.push_str(&match part {
                Segment::Seq { index } => index.to_string(),
                Segment::Map { key } => pointer_component(key),
                Segment::Enum { variant } => pointer_component(variant),
                Segment::Unknown => String::new(),
            });
        }
        vec![ValidationError::new(
            path,
            "invalid_schema",
            error.inner().to_string(),
        )]
    })?;
    for (index, entry) in pack.entries.iter_mut().enumerate() {
        price_numbers::normalize(&mut entry.data).map_err(|()| {
            vec![ValidationError::new(
                format!("/entries/{index}/data"),
                "domain_value",
                "Numeric value is outside the supported range.",
            )]
        })?;
    }
    let errors = validate_pack(&pack);
    if errors.is_empty() {
        Ok(pack)
    } else {
        Err(errors)
    }
}

fn validate_pack(pack: &Pack) -> Vec<ValidationError> {
    let mut errors = semantic::check_pack(pack);
    let manifest = &pack.manifest;
    let legacy_focus = legacy::focused_casting_revision(pack);
    // The SemVer library also checks numeric overflow in a parsed version component.
    check_version(&manifest.version, "/manifest/version", &mut errors);
    let mut sources = BTreeMap::new();
    for (index, source) in manifest.sources.iter().enumerate() {
        match sources.entry(source.id.as_str()) {
            MapEntry::Vacant(slot) => {
                slot.insert(source.edition.as_str());
            }
            MapEntry::Occupied(_) => errors.push(ValidationError::new(
                format!("/manifest/sources/{index}/id"),
                "duplicate_source",
                "Source IDs must be unique within a manifest.",
            )),
        }
    }
    let mut dependencies = BTreeSet::new();
    for (index, dependency) in manifest.dependencies.iter().enumerate() {
        let path = format!("/manifest/dependencies/{index}");
        check_version(&dependency.version, &format!("{path}/version"), &mut errors);
        if dependency.id == manifest.id {
            errors.push(ValidationError::new(
                format!("{path}/id"),
                "self_dependency",
                format!(
                    "A pack cannot depend on itself: {}@{} → {}@{}.",
                    manifest.id, manifest.version, dependency.id, dependency.version
                ),
            ));
        } else if !dependencies.insert(&dependency.id) {
            errors.push(ValidationError::new(
                format!("{path}/id"),
                "duplicate_dependency",
                "A dependency can pin only one release.",
            ));
        }
    }
    let mut assets = BTreeSet::new();
    for (index, asset) in manifest.assets.iter().enumerate() {
        let path = format!("/manifest/assets/{index}/path");
        if !archive::is_asset_path(&asset.path) {
            errors.push(ValidationError::new(
                &path,
                "invalid_asset_path",
                "Expected a safe relative path under assets/.",
            ));
        }
        if !assets.insert(asset.path.as_str()) {
            errors.push(ValidationError::new(
                path,
                "duplicate_asset",
                "This asset path has already been declared.",
            ));
        }
    }
    let languages: BTreeSet<_> = manifest.languages.iter().map(String::as_str).collect();
    let illustrated: BTreeSet<_> = pack
        .entries
        .iter()
        .filter(|entry| !entry.illustrations.is_empty())
        .map(|entry| entry.id.as_str())
        .collect();
    let mut ids = BTreeSet::new();
    for (index, entry) in pack.entries.iter().enumerate() {
        let path = format!("/entries/{index}");
        if !ids.insert(&entry.id) {
            errors.push(ValidationError::new(
                format!("{path}/id"),
                "duplicate_id",
                "Only one revision of an entry can appear in a release.",
            ));
        }
        if !entry
            .id
            .starts_with(&format!("{}.{}.", entry.kind, entry.source))
        {
            errors.push(ValidationError::new(
                format!("{path}/id"),
                "invalid_entry_id",
                "Entry ID must begin with its exact kind and source.",
            ));
        }
        let edition = sources.get(entry.source.as_str()).copied();
        if edition.is_none() {
            errors.push(ValidationError::new(
                format!("{path}/source"),
                "unknown_source",
                "Declare the entry's source in the manifest.",
            ));
        }
        check_languages(
            entry.translations.keys(),
            &languages,
            &format!("{path}/translations"),
            &mut errors,
        );
        if let Some(thumbnail) = &entry.thumbnail {
            let thumbnail_path = format!("{path}/thumbnail");
            if !matches!(entry.kind.as_str(), "species" | "lineage") {
                errors.push(ValidationError::new(
                    thumbnail_path.clone(),
                    "invalid_thumbnail",
                    "Only species and lineages may have a thumbnail.",
                ));
            }
            if !assets.contains(thumbnail.as_str()) {
                errors.push(ValidationError::new(
                    thumbnail_path,
                    "unknown_asset",
                    "Declare the thumbnail in this pack's manifest.",
                ));
            }
        }
        if let Some(source) = &entry.thumbnail_source
            && (entry.thumbnail.is_none()
                || source == &entry.id
                || !illustrated.contains(source.as_str()))
        {
            errors.push(ValidationError::new(
                format!("{path}/thumbnailSource"),
                "invalid_thumbnail_source",
                "A thumbnail source must be a different illustrated entry in the same release.",
            ));
        }
        let mut attached = BTreeSet::new();
        for (index, illustration) in entry.illustrations.iter().enumerate() {
            let illustration_path = format!("{path}/illustrations/{index}");
            if !assets.contains(illustration.path.as_str()) {
                errors.push(ValidationError::new(
                    format!("{illustration_path}/path"),
                    "unknown_asset",
                    "Declare the illustration in this pack's manifest.",
                ));
            }
            if !attached.insert(illustration.path.as_str()) {
                errors.push(ValidationError::new(
                    format!("{illustration_path}/path"),
                    "duplicate_illustration",
                    "Each image path may appear only once on an entry.",
                ));
            }
            check_languages(
                illustration.alt.keys(),
                &languages,
                &format!("{illustration_path}/alt"),
                &mut errors,
            );
        }
        if let Some(asset) = entry
            .data
            .pointer("/vtt/tokenAsset")
            .and_then(Value::as_str)
            && !assets.contains(asset)
        {
            errors.push(ValidationError::new(
                format!("{path}/data/vtt/tokenAsset"),
                "unknown_asset",
                "Declare the VTT token asset in this pack's manifest.",
            ));
        }
        let data_path = format!("{path}/data");
        if legacy_focus == Some(entry.revision)
            && legacy::focused_casting_pins()["feature"] == entry.id
            && legacy::focused_casting_pins()["source"] == entry.source
        {
            // Validate the historical declaration's effective scope. Persist the
            // original entry so reinstall and existing revision pins stay exact.
            let mut data = entry.data.clone();
            data["concentrationCheck"]["allSpells"] = Value::Bool(true);
            errors.extend(domain_schema::validate_data(&entry.kind, &data, &data_path));
        } else {
            errors.extend(domain_schema::validate_data(
                &entry.kind,
                &entry.data,
                &data_path,
            ));
        }
        if let Some(edition) = edition {
            domain_schema::check_source_edition(entry, edition, &data_path, &mut errors);
        }
        errors.extend(relations::check_types(entry, &path));
    }
    if errors.is_empty() {
        check_package_contents(pack, &mut errors);
    }
    errors
}

// A package can contain another sealed package. Only follow those grants, never
// ordinary item references. Cross-pack references follow the dependency DAG.
fn check_package_contents(pack: &Pack, errors: &mut Vec<ValidationError>) {
    let packages: BTreeMap<_, _> = pack
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.kind == "equipment" && entry.data["fixedPackage"] == true)
        .map(|(index, entry)| (entry.id.as_str(), (index, &entry.data["grants"])))
        .collect();
    let mut visited = BTreeSet::new();
    let mut active = BTreeSet::new();
    // Keep the traversal off the call stack even for a deeply nested import.
    for &root in packages.keys() {
        let mut stack = vec![(root, false)];
        while let Some((id, leaving)) = stack.pop() {
            if leaving {
                active.remove(id);
                visited.insert(id);
                continue;
            }
            if visited.contains(id) {
                continue;
            }
            let (index, grants) = packages[id];
            active.insert(id);
            stack.push((id, true));
            for (position, grant) in grants.as_array().into_iter().flatten().enumerate() {
                let Some(child) = grant["entry"]["target"].as_str() else {
                    continue;
                };
                if active.contains(child) {
                    errors.push(ValidationError::new(
                        format!("/entries/{index}/data/grants/{position}/entry/target"),
                        "package_cycle",
                        "Un pacco non può contenere sé stesso, neppure tramite altri pacchi.",
                    ));
                    return;
                }
                if packages.contains_key(child) {
                    stack.push((child, false));
                }
            }
        }
    }
}

fn check_languages<'a>(
    used: impl Iterator<Item = &'a String>,
    declared: &BTreeSet<&str>,
    path: &str,
    errors: &mut Vec<ValidationError>,
) {
    for language in used {
        if !declared.contains(language.as_str()) {
            errors.push(ValidationError::new(
                format!("{path}/{language}"),
                "undeclared_language",
                "Declare the language in the manifest.",
            ));
        }
    }
}

fn check_version(version: &str, path: &str, errors: &mut Vec<ValidationError>) {
    if semver::Version::parse(version).is_err() {
        errors.push(ValidationError::new(
            path,
            "invalid_version",
            "Expected an exact semantic version, for example 1.0.0.",
        ));
    }
}
