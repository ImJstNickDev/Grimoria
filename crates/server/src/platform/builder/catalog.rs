use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::HeaderMap,
};
use grimoria_compendium::{
    Relation,
    builder::{CatalogEntry, EntryRef, guided_background_issue, is_skill_or_tool_proficiency},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgPool, Postgres, Transaction, types::Json as SqlJson};
use uuid::Uuid;

use super::{legacy_printing, performance, storage};
use crate::platform::{Problem, Result};

mod cache;
pub(super) use cache::PreviewCache;

#[cfg(test)]
#[path = "catalog/tests.rs"]
mod tests;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Metadata {
    pub reference: EntryRef,
    pub kind: String,
    pub name: String,
    pub source: String,
    pub source_name: String,
    pub edition: String,
    pub family: String,
}

pub(super) struct ResolvedEntry {
    pub metadata: Metadata,
    pub release_id: Uuid,
    pub thumbnail: bool,
    pub engine: CatalogEntry,
    sheet_pin: bool,
    current_grant_context: bool,
}

#[derive(Default)]
pub(super) struct ResolvedCatalog {
    active: BTreeMap<EntryRef, ResolvedEntry>,
    pinned: BTreeMap<EntryRef, ResolvedEntry>,
    fingerprint: Option<Vec<u8>>,
    pub(super) legacy_printing_overrides: BTreeSet<EntryRef>,
}

impl ResolvedCatalog {
    pub(super) fn find_active(&self, reference: &EntryRef) -> Option<&ResolvedEntry> {
        self.active.get(reference)
    }

    // Only use references emitted by an evaluated build. A qualified grant is
    // pinnable on activation without making its target a manual choice.
    pub(super) fn find_new_pin(&self, reference: &EntryRef) -> Option<&ResolvedEntry> {
        self.active.get(reference).or_else(|| {
            self.pinned
                .get(reference)
                .filter(|row| row.current_grant_context)
        })
    }

    pub(super) fn find(&self, reference: &EntryRef) -> Option<&ResolvedEntry> {
        self.pinned
            .get(reference)
            .or_else(|| self.active.get(reference))
    }

    pub(super) fn historical_sheet_pins(&self) -> impl Iterator<Item = &EntryRef> {
        self.pinned
            .iter()
            .chain(
                self.active
                    .iter()
                    .filter(|(_, row)| row.engine.kind == "feat"),
            )
            .filter(|(_, row)| row.sheet_pin)
            .map(|(reference, _)| reference)
    }

    pub(super) fn pinned_creation_language_rules(&self) -> impl Iterator<Item = &EntryRef> {
        self.active
            .values()
            .chain(self.pinned.values())
            .filter(|row| {
                row.sheet_pin
                    && row.engine.kind == "rule"
                    && row.engine.data["characterLanguages"] == "2024"
            })
            .map(|row| &row.engine.reference)
    }

    pub(super) fn acquired_subclasses(&self) -> impl Iterator<Item = &EntryRef> {
        self.active
            .values()
            .chain(self.pinned.values())
            .filter(|row| row.sheet_pin && row.engine.kind == "subclass")
            .map(|row| &row.engine.reference)
    }

    pub(super) fn entries(&self) -> Vec<CatalogEntry> {
        self.active
            .values()
            .chain(self.pinned.values())
            .map(|entry| entry.engine.clone())
            .collect()
    }
}

#[derive(FromRow)]
struct Row {
    release_id: Uuid,
    pack_id: String,
    version: String,
    entry_id: String,
    revision: i32,
    kind: String,
    name: String,
    source_id: String,
    source_name: String,
    edition: String,
    family: String,
    homebrew: bool,
    sheet_pin: bool,
    printing_authorized: bool,
    data: Value,
    thumbnail: bool,
    relations: SqlJson<Vec<Relation>>,
    dependencies: SqlJson<BTreeMap<String, String>>,
    selectable: bool,
    operational_provider: bool,
    operational_grants: SqlJson<BTreeMap<String, EntryRef>>,
    qualified_grants: SqlJson<BTreeMap<String, BTreeMap<String, EntryRef>>>,
    current_grant_context: bool,
    fingerprint: Option<Vec<u8>>,
}

impl From<Row> for ResolvedEntry {
    fn from(row: Row) -> Self {
        let reference = EntryRef {
            pack_id: row.pack_id,
            pack_version: row.version,
            entry_id: row.entry_id,
            revision: row.revision,
        };
        let engine = CatalogEntry {
            reference: reference.clone(),
            kind: row.kind.clone(),
            name: row.name.clone(),
            edition: row.edition.clone(),
            homebrew: row.homebrew,
            data: row.data,
            relations: row.relations.0,
            dependencies: row.dependencies.0,
            selectable: row.selectable,
            operational: grimoria_compendium::builder::OperationalBindings {
                provider: row.operational_provider,
                grants: row.operational_grants.0,
                qualified_grants: row.qualified_grants.0,
            },
        };
        Self {
            metadata: Metadata {
                reference,
                kind: row.kind,
                name: row.name,
                source: row.source_id,
                source_name: row.source_name,
                edition: row.edition,
                family: row.family,
            },
            release_id: row.release_id,
            thumbnail: row.thumbnail,
            sheet_pin: row.sheet_pin,
            current_grant_context: row.current_grant_context,
            engine,
        }
    }
}

const MECHANICAL_KINDS: &[&str] = &[
    "class",
    "subclass",
    "progression",
    "resource",
    "feature",
    "option",
    "species",
    "lineage",
    "trait",
    "background",
    "feat",
    "spell",
    "currency",
    "item",
    "weapon",
    "armor",
    "shield",
    "equipment",
    "magic-item",
    "action",
    "condition",
    "effect",
    "rule",
    "damage-type",
    "language",
    "skill",
    "proficiency",
];

pub(super) async fn active(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    is_dm: bool,
) -> Result<ResolvedCatalog> {
    resolve(tx, campaign, account, is_dm, Selection::Guided(None), false).await
}

pub(super) async fn active_for(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    is_dm: bool,
    references: &[EntryRef],
) -> Result<ResolvedCatalog> {
    if references.is_empty() {
        return Ok(ResolvedCatalog::default());
    }
    resolve(
        tx,
        campaign,
        account,
        is_dm,
        Selection::Exact(None, references),
        false,
    )
    .await
}

pub(super) async fn with_pins(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    is_dm: bool,
    character: Uuid,
) -> Result<ResolvedCatalog> {
    resolve(
        tx,
        campaign,
        account,
        is_dm,
        Selection::Guided(Some(character)),
        false,
    )
    .await
}

pub(super) async fn for_legacy_printings(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    character: Option<Uuid>,
    printings: &[legacy_printing::Pin],
) -> Result<ResolvedCatalog> {
    resolve(
        tx,
        campaign,
        account,
        false,
        Selection::Printings(character, printings),
        false,
    )
    .await
}

/// Resolve acquired casting classes and progressions with the same active and
/// historical authorization as the guided catalog. Study reads spells separately.
pub(super) async fn spell_progressions(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    character: Uuid,
    classes: &[EntryRef],
) -> Result<Vec<CatalogEntry>> {
    let rows =
        sqlx::query_as::<_, SpellProgressionRow>(include_str!("catalog/spell_progressions.sql"))
            .bind(campaign)
            .bind(account)
            .bind(character)
            .bind(SqlJson(classes))
            .fetch_all(&mut **tx)
            .await?;
    let mut resolved = BTreeSet::new();
    rows.into_iter()
        .map(|row| {
            let reference = EntryRef {
                pack_id: row.pack_id,
                pack_version: row.version,
                entry_id: row.entry_id,
                revision: row.revision,
            };
            if !resolved.insert((reference.clone(), row.selectable)) {
                return Err(Problem::internal());
            }
            Ok(CatalogEntry {
                reference,
                kind: row.kind,
                name: row.name,
                edition: row.edition,
                homebrew: row.homebrew,
                data: row.data,
                relations: Vec::new(),
                dependencies: row.dependencies.0,
                selectable: row.selectable,
                operational: Default::default(),
            })
        })
        .collect()
}

#[derive(FromRow)]
struct SpellProgressionRow {
    pack_id: String,
    version: String,
    entry_id: String,
    revision: i32,
    kind: String,
    name: String,
    edition: String,
    homebrew: bool,
    data: Value,
    dependencies: SqlJson<BTreeMap<String, String>>,
    selectable: bool,
}

enum Selection<'a> {
    Guided(Option<Uuid>),
    Printings(Option<Uuid>, &'a [legacy_printing::Pin]),
    Exact(Option<Uuid>, &'a [EntryRef]),
    SkillOrTool(Option<Uuid>),
}

pub(in crate::platform) async fn proficiency_catalog(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    character: Uuid,
) -> Result<Vec<(Uuid, CatalogEntry)>> {
    let catalogue = resolve(
        tx,
        campaign,
        account,
        false,
        Selection::SkillOrTool(Some(character)),
        false,
    )
    .await?;
    Ok(catalogue
        .active
        .into_values()
        .chain(catalogue.pinned.into_values())
        .filter(|row| {
            !row.engine.operational.provider
                && matches!(row.engine.kind.as_str(), "skill" | "equipment")
        })
        .map(|row| (row.release_id, row.engine))
        .collect())
}

pub(in crate::platform) async fn visible_tool(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    character: Uuid,
    reference: &EntryRef,
) -> Result<bool> {
    let catalogue = resolve(
        tx,
        campaign,
        account,
        false,
        Selection::Exact(Some(character), std::slice::from_ref(reference)),
        false,
    )
    .await?;
    Ok(catalogue.find(reference).is_some_and(|row| {
        !row.engine.operational.provider
            && row.engine.kind == "equipment"
            && is_skill_or_tool_proficiency(&row.engine.kind, &row.engine.data)
    }))
}

pub(in crate::platform) async fn tool_options(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
) -> Result<Vec<Value>> {
    let catalogue = resolve(
        tx,
        campaign,
        account,
        false,
        Selection::SkillOrTool(None),
        false,
    )
    .await?;
    let mut tools: Vec<_> = catalogue
        .active
        .into_values()
        .filter(|row| {
            row.engine.kind == "equipment"
                && is_skill_or_tool_proficiency(&row.engine.kind, &row.engine.data)
        })
        .collect();
    tools.sort_by(|left, right| {
        left.metadata
            .name
            .cmp(&right.metadata.name)
            .then_with(|| left.metadata.reference.cmp(&right.metadata.reference))
    });
    Ok(tools.into_iter().map(|row| serde_json::json!({
        "reference":row.metadata.reference, "name":row.metadata.name, "source":row.metadata.source_name
    })).collect())
}

async fn resolve(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    account: Uuid,
    is_dm: bool,
    selection: Selection<'_>,
    include_fingerprint: bool,
) -> Result<ResolvedCatalog> {
    let (character, kinds, references, printings) = match selection {
        Selection::Guided(character) => (character, MECHANICAL_KINDS, &[][..], &[][..]),
        Selection::Printings(character, printings) => {
            (character, MECHANICAL_KINDS, &[][..], printings)
        }
        Selection::Exact(character, references) => (character, &[][..], references, &[][..]),
        Selection::SkillOrTool(character) => {
            (character, &["skill", "equipment"][..], &[][..], &[][..])
        }
    };
    let sql = performance::phase("catalog_sql");
    let rows = sqlx::query_as::<_, Row>(include_str!("catalog/resolve.sql"))
        .bind(campaign)
        .bind(account)
        .bind(is_dm)
        .bind(character)
        .bind(kinds)
        .bind(SqlJson(references))
        .bind(include_fingerprint)
        .bind(SqlJson(printings))
        .fetch_all(&mut **tx)
        .await?;
    drop(sql);
    performance::count("catalog_rows", rows.len());
    let _map = performance::phase("catalog_map");
    let mut resolved = ResolvedCatalog {
        fingerprint: rows.first().and_then(|row| row.fingerprint.clone()),
        ..ResolvedCatalog::default()
    };
    for row in rows {
        let printing_authorized = row.printing_authorized;
        let entry = ResolvedEntry::from(row);
        if printing_authorized {
            resolved
                .legacy_printing_overrides
                .insert(entry.metadata.reference.clone());
        }
        let entries = if entry.engine.selectable {
            &mut resolved.active
        } else {
            &mut resolved.pinned
        };
        if entries
            .insert(entry.metadata.reference.clone(), entry)
            .is_some()
        {
            return Err(Problem::internal());
        }
    }
    Ok(resolved)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CatalogQuery {
    kind: Option<String>,
    q: Option<String>,
    offset: Option<u32>,
    limit: Option<u32>,
    purchasable: Option<bool>,
}

pub(super) async fn list(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<CatalogQuery>,
) -> Result<Json<Value>> {
    let (mut tx, viewer) = storage::context(&db, &headers, campaign).await?;
    let q = query.q.as_deref().unwrap_or("").trim();
    if q.chars().count() > 256 || q.contains('\0') {
        return Err(Problem::bad("Testo di ricerca non valido."));
    }
    let kind = query.kind.as_deref().filter(|kind| !kind.is_empty());
    if kind.is_some_and(|kind| kind.len() > 64 || kind.contains('\0')) {
        return Err(Problem::bad("Categoria non valida."));
    }
    let limit = query.limit.unwrap_or(50);
    if !(1..=200).contains(&limit) {
        return Err(Problem::bad("La pagina può contenere da 1 a 200 voci."));
    }

    let mut result: Value = sqlx::query_scalar(concat!(
        include_str!("catalog/list.sql"),
        include_str!("../catalog/price.sql"),
        include_str!("catalog/list_page.sql"),
    ))
    .bind(campaign)
    .bind(viewer.account)
    .bind(viewer.is_dm)
    .bind(kind)
    .bind(q)
    .bind(i64::from(query.offset.unwrap_or_default()))
    .bind(i64::from(limit))
    .bind(query.purchasable.unwrap_or_default())
    .fetch_one(&mut *tx)
    .await?;
    for entry in result["entries"]
        .as_array_mut()
        .ok_or_else(Problem::internal)?
    {
        let entry = entry.as_object_mut().ok_or_else(Problem::internal)?;
        if let Some(policy) = entry.remove("_backgroundPolicy") {
            let edition = entry["edition"].as_str().ok_or_else(Problem::internal)?;
            let homebrew = policy["homebrew"].as_bool().ok_or_else(Problem::internal)?;
            if guided_background_issue(edition, homebrew, &policy["data"]).is_some() {
                entry.insert("guidedSelectable".into(), Value::Bool(false));
            }
        }
    }
    tx.commit().await?;
    Ok(Json(result))
}
