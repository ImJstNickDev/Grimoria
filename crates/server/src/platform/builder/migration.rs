use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use grimoria_compendium::builder::{
    BuilderInput, CatalogEntry, EntryRef, RestProficiencyOptions, is_skill_or_tool_proficiency,
    rest_proficiency_profile,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction, types::Json as DbJson};
use uuid::Uuid;

use super::{
    REST_PROFICIENCY_ADVANCEMENTS, catalog, lifecycle, policy, saved_proficiency_advancements,
    storage,
};
use crate::platform::{Problem, Result, events, game::effects::rest_reduction, options};

type Tx<'a> = Transaction<'a, Postgres>;
type Mapping = BTreeMap<EntryRef, EntryRef>;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/migration/preview",
            post(preview),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/migration/apply",
            post(apply),
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MigrationInput {
    pack_id: String,
    from_version: String,
    to_version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApplyInput {
    pack_id: String,
    from_version: String,
    to_version: String,
    expected_sheet_revision: i32,
    expected_lock_revision: String,
    selected_refs: Vec<EntryRef>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Preview {
    sheet_revision: i32,
    lock_revision: String,
    changes: Vec<Change>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Change {
    from: EntryRef,
    to: Option<EntryRef>,
    name: String,
    target_name: Option<String>,
    status: ChangeStatus,
    reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Dependency {
    from: Option<EntryRef>,
    to: Option<EntryRef>,
    from_name: Option<String>,
    to_name: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum ChangeStatus {
    Changed,
    Unchanged,
    Replaced,
    Retired,
}

#[derive(sqlx::FromRow)]
struct SheetRow {
    account_id: Uuid,
    status: String,
    mode: String,
    revision: i32,
    build: DbJson<BuilderInput>,
    state: Value,
    evaluation: Option<Value>,
}

#[derive(sqlx::FromRow)]
struct Difference {
    entry_id: String,
    revision: i32,
    name: String,
    data_changed: bool,
    successor_count: i64,
    target_entry_id: Option<String>,
    target_revision: Option<i32>,
    target_name: Option<String>,
    target_visible: bool,
    has_waiver: bool,
    dependencies: DbJson<Vec<Dependency>>,
}

impl Difference {
    fn change(self, input: &MigrationInput, editable: bool) -> Change {
        let from = EntryRef {
            pack_id: input.pack_id.clone(),
            pack_version: input.from_version.clone(),
            entry_id: self.entry_id,
            revision: self.revision,
        };
        let to = self
            .target_entry_id
            .zip(self.target_revision)
            .map(|(entry_id, revision)| EntryRef {
                pack_id: input.pack_id.clone(),
                pack_version: input.to_version.clone(),
                entry_id,
                revision,
            });
        let status = match &to {
            None => ChangeStatus::Retired,
            Some(target) if target.entry_id != from.entry_id => ChangeStatus::Replaced,
            Some(_) if self.data_changed => ChangeStatus::Changed,
            Some(_) => ChangeStatus::Unchanged,
        };
        let reason = if !editable {
            Some("La scheda deve essere attiva e senza avanzamenti o esiti di morte in sospeso.")
        } else if to.is_none() {
            if self.successor_count > 1 {
                Some(
                    "Più voci indicano questa revisione come origine. Rimane il riferimento fissato.",
                )
            } else {
                Some("La voce rimane consultabile nella revisione fissata sulla scheda.")
            }
        } else if !self.target_visible {
            Some("La revisione proposta non è disponibile al titolare della scheda.")
        } else if self.has_waiver {
            Some("La deroga del Dungeon Master è legata alla revisione fissata sulla scheda.")
        } else {
            None
        };
        Change {
            from,
            to,
            name: self.name,
            target_name: self.target_name,
            status,
            reason,
            dependencies: self.dependencies.0,
        }
    }
}

async fn context<'a>(
    db: &'a PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
) -> Result<(Tx<'a>, Uuid)> {
    // The shared campaign row lock acquired by role_in serializes catalog lock changes.
    let (mut tx, viewer) = storage::context(db, headers, campaign).await?;
    if !viewer.is_dm {
        return Err(Problem::forbidden());
    }
    options::require_module_tx(&mut tx, campaign, "compendium").await?;
    Ok((tx, viewer.account))
}

async fn sheet(tx: &mut Tx<'_>, campaign: Uuid, character: Uuid, write: bool) -> Result<SheetRow> {
    const QUERY: &str =
        "SELECT c.status,s.account_id,s.mode,s.revision,s.build,s.state,s.evaluation
        FROM grimoria.characters c JOIN grimoria.character_sheets s
          ON c.campaign_id=s.campaign_id AND c.id=s.character_id
        WHERE s.campaign_id=$1 AND s.character_id=$2";
    let lock = if write {
        " FOR UPDATE OF c,s"
    } else {
        " FOR SHARE OF c,s"
    };
    Ok(
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{QUERY}{lock}")))
            .bind(campaign)
            .bind(character)
            .fetch_one(&mut **tx)
            .await?,
    )
}

async fn editable(tx: &mut Tx<'_>, character: Uuid, sheet: &SheetRow) -> Result<bool> {
    let state = lifecycle::view(tx, character).await?;
    Ok(sheet.status == "active"
        && state.death_state == lifecycle::DeathState::Alive
        && state.advancement.is_none())
}

async fn lock_revision(tx: &mut Tx<'_>, campaign: Uuid) -> Result<String> {
    let (release_ids, latest): (Vec<Uuid>, Option<Uuid>) = sqlx::query_as(
        "SELECT ARRAY(SELECT release_id FROM grimoria.campaign_catalog_packs
                       WHERE campaign_id=$1 ORDER BY release_id),
                (SELECT id FROM grimoria.audit_entries WHERE campaign_id=$1 AND action='catalog.lock.updated'
                 ORDER BY occurred_at DESC,id DESC LIMIT 1)",
    )
    .bind(campaign)
    .fetch_one(&mut **tx)
    .await?;
    // Including the revision event detects a selection changed and restored after preview.
    let mut hash = Sha256::new();
    hash.update((release_ids.len() as u64).to_be_bytes());
    for release in release_ids.into_iter().chain(latest) {
        hash.update(release.as_bytes());
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn lock_changed() -> Problem {
    Problem::new(
        StatusCode::CONFLICT,
        "catalog_lock_changed",
        "La selezione dei manuali è cambiata. Riapri il confronto.",
    )
}

fn sheet_changed() -> Problem {
    Problem::new(
        StatusCode::CONFLICT,
        "sheet_changed",
        "La scheda è cambiata. Riapri il confronto.",
    )
}

fn state_reference_paths(state: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    for (field, suffix) in [
        ("references", ""),
        ("items", "/reference"),
        ("effects", "/reference"),
        ("resources", "/reference"),
    ] {
        if let Some(rows) = state.get(field).and_then(Value::as_array) {
            paths.extend((0..rows.len()).map(|index| format!("/{field}/{index}{suffix}")));
        }
    }
    for (index, choice) in state["restChoices"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        for field in ["source", "feature", "option"] {
            paths.push(format!("/restChoices/{index}/{field}"));
        }
        if let Some(proficiencies) = choice["proficiencies"].as_array() {
            paths.extend(
                (0..proficiencies.len()).map(|i| format!("/restChoices/{index}/proficiencies/{i}")),
            );
        }
    }
    if let Some(swaps) = state["restProficiencyChoices"].as_array() {
        for index in 0..swaps.len() {
            for field in ["source", "initial", "selected"] {
                paths.push(format!("/restProficiencyChoices/{index}/{field}"));
            }
        }
    }
    if let Some(levels) = state[REST_PROFICIENCY_ADVANCEMENTS].as_object() {
        for (level, swaps) in levels {
            if let Some(swaps) = swaps.as_array() {
                for index in 0..swaps.len() {
                    for field in ["source", "initial", "selected"] {
                        paths.push(format!(
                            "/{REST_PROFICIENCY_ADVANCEMENTS}/{level}/{index}/{field}"
                        ));
                    }
                }
            }
        }
    }
    for (index, preparation) in state["restPreparedSpells"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        paths.push(format!("/restPreparedSpells/{index}/class"));
        for field in ["prepared", "baseline"] {
            if let Some(spells) = preparation[field].as_array() {
                paths.extend(
                    (0..spells.len())
                        .map(|spell| format!("/restPreparedSpells/{index}/{field}/{spell}")),
                );
            }
        }
    }
    paths
}

fn read_reference(value: &Value) -> Result<EntryRef> {
    EntryRef::deserialize(value).map_err(|_| Problem::internal())
}

fn evaluated_references(evaluation: Option<&Value>) -> Result<BTreeSet<EntryRef>> {
    evaluation
        .and_then(|report| report.get("references"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(read_reference)
        .collect()
}

fn references(
    build: &BuilderInput,
    state: &Value,
    evaluation: Option<&Value>,
) -> Result<BTreeSet<EntryRef>> {
    let mut references = evaluated_references(evaluation)?;
    references.extend(build.explicit_references().cloned());
    for reference in state_reference_paths(state)
        .iter()
        .filter_map(|path| state.pointer(path).filter(|value| !value.is_null()))
    {
        references.insert(read_reference(reference)?);
    }
    Ok(references)
}

async fn differences(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    actor: Uuid,
    sheet: &SheetRow,
    input: &MigrationInput,
    editable: bool,
) -> Result<Vec<Change>> {
    if input.from_version == input.to_version {
        return Err(Problem::bad(
            "Scegli una release diversa da quella fissata sulla scheda.",
        ));
    }
    let current: Uuid = sqlx::query_scalar(
        "SELECT r.id FROM grimoria.campaign_catalog_packs p JOIN grimoria.catalog_releases r ON r.id=p.release_id
         WHERE p.campaign_id=$1 AND r.pack_id=$2 AND r.version=$3 AND (r.campaign_id IS NULL OR r.campaign_id=$1)",
    )
    .bind(campaign)
    .bind(&input.pack_id)
    .bind(&input.to_version)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(lock_changed)?;
    let (language, owner_is_dm): (String, bool) = sqlx::query_as(
        "SELECT coalesce((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$1),'it'),
                EXISTS(SELECT FROM grimoria.memberships WHERE campaign_id=$2 AND account_id=$3
                       AND role='dm' AND revoked_at IS NULL)",
    )
    .bind(actor)
    .bind(campaign)
    .bind(sheet.account_id)
    .fetch_one(&mut **tx)
    .await?;
    let live = references(&sheet.build.0, &sheet.state, sheet.evaluation.as_ref())?;
    let ids: Vec<_> = live
        .iter()
        .filter(|reference| {
            reference.pack_id == input.pack_id && reference.pack_version == input.from_version
        })
        .map(|reference| reference.entry_id.as_str())
        .collect();
    let differences: Vec<Difference> = sqlx::query_as(include_str!("migration_changes.sql"))
        .bind(campaign)
        .bind(character)
        .bind(language)
        .bind(&input.from_version)
        .bind(current)
        .bind(sheet.account_id)
        .bind(owner_is_dm)
        .bind(ids)
        .fetch_all(&mut **tx)
        .await?;
    Ok(differences
        .into_iter()
        .map(|diff| diff.change(input, editable))
        .filter(|change| live.contains(&change.from))
        .collect())
}

async fn preview(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<MigrationInput>,
) -> Result<Json<Preview>> {
    let (mut tx, actor) = context(&db, &headers, campaign).await?;
    let sheet = sheet(&mut tx, campaign, character, false).await?;
    let editable = editable(&mut tx, character, &sheet).await?;
    let changes = differences(
        &mut tx, campaign, character, actor, &sheet, &input, editable,
    )
    .await?;
    let lock_revision = lock_revision(&mut tx, campaign).await?;
    tx.commit().await?;
    Ok(Json(Preview {
        sheet_revision: sheet.revision,
        lock_revision,
        changes,
    }))
}

fn selection(input: Vec<EntryRef>, changes: &[Change]) -> Result<Mapping> {
    if input.is_empty() {
        return Err(Problem::bad(
            "Seleziona almeno un riferimento da aggiornare.",
        ));
    }
    let allowed: BTreeMap<_, _> = changes
        .iter()
        .filter(|change| change.reason.is_none())
        .filter_map(|change| change.to.as_ref().map(|to| (&change.from, to)))
        .collect();
    let mut mapping = Mapping::new();
    for reference in input {
        let target = allowed.get(&reference).ok_or_else(|| {
            Problem::conflict("Un riferimento selezionato non può essere aggiornato.")
        })?;
        if mapping.insert(reference, (*target).clone()).is_some() {
            return Err(Problem::bad(
                "Seleziona ciascun riferimento una sola volta.",
            ));
        }
    }
    Ok(mapping)
}

fn remap_ref(reference: &mut EntryRef, mapping: &Mapping) {
    if let Some(mapped) = mapping.get(reference) {
        *reference = mapped.clone();
    }
}

fn remap_choice_key(key: &str, keys: &BTreeMap<String, String>) -> String {
    key.split('/')
        .map(|part| keys.get(part).map_or(part, String::as_str))
        .collect::<Vec<_>>()
        .join("/")
}

fn remap_build(build: &mut BuilderInput, mapping: &Mapping) -> Result<()> {
    for reference in build
        .species
        .iter_mut()
        .chain(&mut build.background)
        .chain(&mut build.classes)
        .chain(&mut build.equipped)
        .chain(
            build
                .purchases
                .iter_mut()
                .map(|purchase| &mut purchase.entry),
        )
    {
        remap_ref(reference, mapping);
    }
    let keys: BTreeMap<_, _> = mapping
        .iter()
        .map(|(from, to)| (from.key(), to.key()))
        .collect();
    let option = |key: String| keys.get(&key).cloned().unwrap_or(key);
    let choice = |key: String| remap_choice_key(&key, &keys);
    for (id, selected) in std::mem::take(&mut build.choices) {
        if build
            .choices
            .insert(choice(id), selected.into_iter().map(&option).collect())
            .is_some()
        {
            return Err(selection_conflict());
        }
    }
    for (id, mut replacement) in std::mem::take(&mut build.replacements) {
        replacement.choice_id = choice(replacement.choice_id);
        replacement.old_option = option(replacement.old_option);
        replacement.new_option = option(replacement.new_option);
        if build.replacements.insert(choice(id), replacement).is_some() {
            return Err(selection_conflict());
        }
    }
    Ok(())
}

fn rest_proficiency_compatible(
    source: &CatalogEntry,
    group: &str,
    initial: &CatalogEntry,
    selected: &CatalogEntry,
) -> bool {
    let Ok(Some(profile)) = rest_proficiency_profile(&source.data) else {
        return false;
    };
    matches!(source.kind.as_str(), "feature" | "trait")
        && profile.group == group
        && [initial, selected].into_iter().all(|target| {
            is_skill_or_tool_proficiency(&target.kind, &target.data)
                && match &profile.options {
                    RestProficiencyOptions::Catalog => true,
                    RestProficiencyOptions::Declared(options) => {
                        let reference = &target.reference;
                        let provider = &source.reference;
                        let same_release = reference.pack_id == provider.pack_id
                            && reference.pack_version == provider.pack_version;
                        let dependency = source.dependencies.get(&reference.pack_id)
                            == Some(&reference.pack_version);
                        (same_release || dependency)
                            && options
                                .iter()
                                .any(|option| option.target == reference.entry_id)
                    }
                }
        })
}

fn validate_rest_proficiency_migration(
    state: &Value,
    mapping: &Mapping,
    catalog: &catalog::ResolvedCatalog,
) -> Result<()> {
    let check = |source: &EntryRef, initial: &EntryRef, selected: &EntryRef, group: &str| {
        if !mapping
            .values()
            .any(|target| [source, initial, selected].contains(&target))
        {
            return Ok(());
        }
        let source = &catalog.find(source).ok_or_else(selection_conflict)?.engine;
        let initial = &catalog.find(initial).ok_or_else(selection_conflict)?.engine;
        let selected = &catalog
            .find(selected)
            .ok_or_else(selection_conflict)?
            .engine;
        if !rest_proficiency_compatible(source, group, initial, selected) {
            return Err(selection_conflict());
        }
        Ok(())
    };
    for swap in state["restProficiencyChoices"]
        .as_array()
        .into_iter()
        .flatten()
    {
        check(
            &read_reference(&swap["source"])?,
            &read_reference(&swap["initial"])?,
            &read_reference(&swap["selected"])?,
            swap["group"].as_str().ok_or_else(selection_conflict)?,
        )?;
    }
    for swap in saved_proficiency_advancements(state)?.values().flatten() {
        let (_, group) = swap
            .choice_id
            .rsplit_once('/')
            .ok_or_else(selection_conflict)?;
        check(&swap.source, &swap.initial, &swap.selected, group)?;
    }
    Ok(())
}

fn remap_state(
    state: &mut Value,
    mapping: &Mapping,
    guided_labels: Option<&catalog::ResolvedCatalog>,
) -> Result<()> {
    for path in state_reference_paths(state) {
        if let Some(value) = state.pointer_mut(&path).filter(|value| !value.is_null()) {
            let reference = read_reference(value)?;
            if let Some(mapped) = mapping.get(&reference) {
                *value = storage::serialize(mapped)?;
                if let Some(parent) = path.strip_suffix("/reference") {
                    if path.starts_with("/resources/")
                        && let Some(key) = state.pointer_mut(&format!("{parent}/key"))
                        && key.as_str() == Some(&reference.entry_id)
                    {
                        *key = Value::String(mapped.entry_id.clone());
                    }
                    // Guided inventory and resources store generated catalog labels.
                    // The names entered during transcription remain part of play state.
                    if (path.starts_with("/resources/") || path.starts_with("/items/"))
                        && let Some(labels) = guided_labels
                        && let Some(label) = state.pointer_mut(&format!("{parent}/name"))
                    {
                        let target = labels.find_active(mapped).ok_or_else(selection_conflict)?;
                        *label = Value::String(target.metadata.name.clone());
                    }
                }
            }
        }
    }
    if let Some(levels) = state
        .get_mut(REST_PROFICIENCY_ADVANCEMENTS)
        .and_then(Value::as_object_mut)
    {
        let keys = mapping
            .iter()
            .map(|(from, to)| (from.key(), to.key()))
            .collect();
        for swap in levels
            .values_mut()
            .filter_map(Value::as_array_mut)
            .flatten()
        {
            let id = swap["choiceId"].as_str().ok_or_else(selection_conflict)?;
            swap["choiceId"] = Value::String(remap_choice_key(id, &keys));
        }
    }
    // Alias evidence may mention authorized alternatives the sheet never acquired.
    // Remap their exact keys when selected by the migration without treating them as acquisitions.
    for swap in state
        .get_mut("restProficiencyChoices")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        for field in ["initialAliases", "selectedAliases"] {
            if let Some(aliases) = swap.get_mut(field).and_then(Value::as_array_mut) {
                for alias in aliases {
                    let reference = read_reference(alias)?;
                    if let Some(mapped) = mapping.get(&reference) {
                        *alias = storage::serialize(mapped)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn selection_conflict() -> Problem {
    Problem::new(
        StatusCode::CONFLICT,
        "migration_choices_conflict",
        "Le sostituzioni selezionate non conservano le scelte o le dipendenze della scheda.",
    )
}

async fn apply(
    State(db): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<ApplyInput>,
) -> Result<Json<storage::Sheet>> {
    let (mut tx, actor) = context(&db, &headers, campaign).await?;
    let mut sheet = sheet(&mut tx, campaign, character, true).await?;
    if sheet.revision != input.expected_sheet_revision {
        return Err(sheet_changed());
    }
    if lock_revision(&mut tx, campaign).await? != input.expected_lock_revision {
        return Err(lock_changed());
    }
    if !editable(&mut tx, character, &sheet).await? {
        return Err(Problem::conflict(
            "La scheda deve essere attiva e senza avanzamenti o esiti di morte in sospeso.",
        ));
    }

    let release = MigrationInput {
        pack_id: input.pack_id,
        from_version: input.from_version,
        to_version: input.to_version,
    };
    let changes = differences(&mut tx, campaign, character, actor, &sheet, &release, true).await?;
    let mapping = selection(input.selected_refs, &changes)?;
    let prior = references(&sheet.build.0, &sheet.state, sheet.evaluation.as_ref())?;
    let prior_evaluation = evaluated_references(sheet.evaluation.as_ref())?;
    let owner_is_dm: bool = sqlx::query_scalar("SELECT role='dm' FROM grimoria.memberships WHERE campaign_id=$1 AND account_id=$2 AND revoked_at IS NULL")
        .bind(campaign).bind(sheet.account_id).fetch_one(&mut *tx).await?;
    let destinations: Vec<_> = mapping.values().cloned().collect();
    let targets = catalog::active_for(
        &mut tx,
        campaign,
        sheet.account_id,
        owner_is_dm,
        &destinations,
    )
    .await?;
    if destinations
        .iter()
        .any(|reference| targets.find_active(reference).is_none())
    {
        return Err(selection_conflict());
    }
    let active_form = sheet.state.pointer("/transformation/effectId").cloned();
    let locked_effects = rest_reduction::migration_locked_instances(&sheet.state)?;
    for effect in sheet.state["effects"].as_array_mut().into_iter().flatten() {
        let Some(old) = effect.get("reference").filter(|r| !r.is_null()) else {
            continue;
        };
        let Some(next) = mapping.get(&read_reference(old)?) else {
            continue;
        };
        if active_form.as_ref().is_some_and(|id| id == &effect["id"]) {
            return Err(Problem::conflict(
                "Termina la forma prima di migrare la revisione che la sostiene.",
            ));
        }
        if effect["id"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .is_some_and(|id| locked_effects.contains(&id))
        {
            return Err(Problem::conflict(
                "Termina la riduzione per migrare la sua fonte o la condizione collegata.",
            ));
        }
        if effect["operational"] != true {
            continue;
        }
        let entry = targets.find_active(next).ok_or_else(selection_conflict)?;
        let definition = entry.engine.data.get("rules");
        if effect["definition"]["trigger"] == "activate" {
            if definition != effect.get("definition") {
                return Err(Problem::conflict(
                    "Termina la capacità prima di migrare una definizione di attivazione cambiata.",
                ));
            }
        } else if let Some(definition) = definition {
            if definition["trigger"] != "effectApplied" {
                return Err(selection_conflict());
            }
            effect["definition"] = definition.clone();
        } else if let Some(object) = effect.as_object_mut() {
            object.remove("definition");
        }
    }
    super::language_permission::check_migration(&mut tx, campaign, character, &mapping).await?;
    remap_build(&mut sheet.build.0, &mapping)?;
    remap_state(
        &mut sheet.state,
        &mapping,
        (sheet.mode == "guided").then_some(&targets),
    )?;
    if sheet.mode == "guided" || sheet.evaluation.is_some() {
        let catalog =
            catalog::with_pins(&mut tx, campaign, sheet.account_id, owner_is_dm, character).await?;
        validate_rest_proficiency_migration(&sheet.state, &mapping, &catalog)?;
        sheet.build.0.advancement_proficiencies = saved_proficiency_advancements(&sheet.state)?;
        sheet.build.0.historical_references = prior
            .iter()
            .filter(|reference| !mapping.contains_key(*reference))
            .cloned()
            .collect();
        // A release correction keeps the recorded acquisition at its original level.
        sheet.build.0.historical_references.extend(
            prior_evaluation
                .iter()
                .filter_map(|reference| mapping.get(reference))
                .filter(|reference| {
                    targets
                        .find_active(reference)
                        .is_some_and(|row| row.engine.kind == "feat")
                })
                .cloned(),
        );
        let report = policy::evaluate_for_sheet(
            &mut tx,
            campaign,
            character,
            &catalog,
            &sheet.build.0,
            sheet.evaluation.as_ref(),
        )
        .await?;
        if !report.result.complete
            || report.result.retained_choices != sheet.build.0.choices
            || report.result.retained_replacements != sheet.build.0.replacements
        {
            return Err(selection_conflict());
        }
        sheet.evaluation = Some(storage::serialize(report)?);
    }
    let resulting = references(&sheet.build.0, &sheet.state, sheet.evaluation.as_ref())?;
    let evaluated = evaluated_references(sheet.evaluation.as_ref())?;
    if mapping
        .iter()
        .any(|(from, to)| resulting.contains(from) || !resulting.contains(to))
        || changes.iter().any(|change| {
            change.to.is_some()
                && !mapping.contains_key(&change.from)
                && (!resulting.contains(&change.from)
                    || (prior_evaluation.contains(&change.from)
                        && !evaluated.contains(&change.from)))
        })
    {
        return Err(selection_conflict());
    }

    let before_disclosure =
        crate::platform::people::visible_stats(&mut tx, campaign, character).await?;
    let added: Vec<_> = resulting
        .difference(&prior)
        .filter(|reference| targets.find_active(reference).is_none())
        .cloned()
        .collect();
    let extra =
        catalog::active_for(&mut tx, campaign, sheet.account_id, owner_is_dm, &added).await?;
    for reference in resulting.difference(&prior) {
        let entry = targets
            .find_active(reference)
            .or_else(|| extra.find_active(reference))
            .ok_or_else(selection_conflict)?;
        storage::pin(&mut tx, campaign, sheet.account_id, character, entry).await?;
    }

    crate::platform::game::equipment::migrate_seeded(&mut tx, campaign, character, &sheet.state)
        .await?;
    let revision: i32 = sqlx::query_scalar(
        "UPDATE grimoria.character_sheets SET revision=revision+1,build=$4,state=$5,evaluation=$6,updated_at=now()
         WHERE campaign_id=$1 AND character_id=$2 AND revision=$3 RETURNING revision",
    )
    .bind(campaign)
    .bind(character)
    .bind(sheet.revision)
    .bind(sheet.build)
    .bind(sheet.state)
    .bind(sheet.evaluation)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(sheet_changed)?;
    let replacements: Vec<_> = mapping
        .iter()
        .map(|(from, to)| json!({"from":from,"to":to}))
        .collect();
    storage::append_history(&mut tx, campaign, character, revision, actor, "packMigrated", json!({
        "packId":release.pack_id,"fromVersion":release.from_version,"toVersion":release.to_version,"replacements":replacements
    })).await?;
    events::audit(
        &mut tx,
        actor,
        Some(campaign),
        "builder.sheet.pack_migrated",
        character,
    )
    .await?;
    crate::platform::people::invalidate_changed_stats(
        &mut tx,
        campaign,
        character,
        before_disclosure,
    )
    .await?;
    events::invalidate_for(&mut tx, campaign, sheet.account_id).await?;
    let response = storage::sheet(&mut tx, campaign, actor, true, character).await?;
    tx.commit().await?;
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(id: &str, version: &str) -> EntryRef {
        EntryRef {
            pack_id: "fixture.forge".into(),
            entry_id: id.into(),
            pack_version: version.into(),
            revision: 1,
        }
    }

    #[test]
    fn migration_retains_owned_rest_proficiency_pins_and_remaps_changed_aliases() {
        let mut unrelated = json!({"level":1});
        remap_state(&mut unrelated, &Mapping::new(), None).unwrap();
        assert_eq!(unrelated, json!({"level":1}));
        let source = reference("trait.fixture.training", "1.0.0");
        let initial = reference("skill.fixture.listen", "1.0.0");
        let selected = reference("equipment.fixture.forge-tools", "1.0.0");
        let alias = reference("skill.fixture.hear", "1.0.0");
        let mut state = json!({"restProficiencyChoices":[{
            "source":source, "group":"training", "initial":initial, "selected":selected,
            "initialAliases":[initial, alias], "selectedAliases":[selected]
        }]});
        let empty = BuilderInput::default();
        assert_eq!(
            references(&empty, &state, None).unwrap(),
            BTreeSet::from([source.clone(), initial.clone(), selected.clone()])
        );
        let updated_source = reference(&source.entry_id, "2.0.0");
        let updated_selected = reference(&selected.entry_id, "2.0.0");
        remap_state(
            &mut state,
            &BTreeMap::from([
                (source, updated_source.clone()),
                (selected, updated_selected.clone()),
            ]),
            None,
        )
        .unwrap();
        assert_eq!(
            references(&empty, &state, None).unwrap(),
            BTreeSet::from([
                updated_source.clone(),
                initial.clone(),
                updated_selected.clone()
            ])
        );
        assert_eq!(
            state["restProficiencyChoices"][0],
            json!({
                "source":updated_source,"group":"training","initial":initial,"selected":updated_selected,
                "initialAliases":[initial,alias], "selectedAliases":[updated_selected]
            })
        );
    }

    #[test]
    fn migration_remaps_the_exact_advancement_snapshot_and_its_choice_key() {
        let source = reference("trait.fixture.training", "1.0.0");
        let initial = reference("skill.fixture.listen", "1.0.0");
        let selected = reference("equipment.fixture.forge-tools", "1.0.0");
        let choice_id = format!("{}/species/training", source.key());
        let mut state = json!({(REST_PROFICIENCY_ADVANCEMENTS):{"2":[{
            "source":source, "choiceId":choice_id, "initial":initial, "selected":selected
        }]}});
        assert_eq!(
            references(&BuilderInput::default(), &state, None).unwrap(),
            BTreeSet::from([source.clone(), initial.clone(), selected.clone()])
        );
        let updated_source = reference(&source.entry_id, "2.0.0");
        let new_selection = reference(&selected.entry_id, "2.0.0");
        let choices = BTreeMap::from([
            (source, updated_source.clone()),
            (selected, new_selection.clone()),
        ]);
        remap_state(&mut state, &choices, None).unwrap();
        let history = saved_proficiency_advancements(&state).unwrap();
        let [snapshot] = history[&2].as_slice() else {
            panic!("expected one snapshot")
        };
        assert_eq!(snapshot.source, updated_source);
        assert_eq!(
            snapshot.choice_id,
            format!("{}/species/training", updated_source.key())
        );
        assert_eq!(snapshot.initial, initial);
        assert_eq!(snapshot.selected, new_selection);
    }

    #[test]
    fn migration_requires_compatible_proficiency_source_and_targets() {
        let row = |id: &str, kind: &str, data: Value| CatalogEntry {
            reference: reference(id, "2.0.0"),
            kind: kind.into(),
            name: id.into(),
            edition: "2024".into(),
            homebrew: false,
            data,
            relations: Vec::new(),
            dependencies: BTreeMap::new(),
            selectable: true,
            operational: Default::default(),
        };
        let mut source = row(
            "trait.fixture.training",
            "trait",
            json!({
                "restProficiencyChoice":{"version":1,"trigger":"longRestCompleted","choiceGroup":"training"},
                "choices":[{"id":"training","min":1,"max":1,"selection":{"kind":"skillOrToolProficiency"}}]
            }),
        );
        let initial = row("skill.fixture.listen", "skill", json!({"ability":"wis"}));
        let tool = row(
            "equipment.fixture.forge-tools",
            "equipment",
            json!({"category":"tool"}),
        );
        let category = row(
            "equipment.fixture.generic-tools",
            "equipment",
            json!({"tags":["at"]}),
        );
        assert!(rest_proficiency_compatible(
            &source, "training", &initial, &tool
        ));
        assert!(!rest_proficiency_compatible(
            &source, "study", &initial, &tool
        ));
        assert!(!rest_proficiency_compatible(
            &source, "training", &initial, &category
        ));
        source.data["choices"][0]["selection"] = Value::Null;
        source.data["choices"][0]["options"] = json!([
            {"id":"a","entry":{"target":initial.reference.entry_id},"grants":[{"kind":"proficiency","entry":{"target":initial.reference.entry_id}}]},
            {"id":"b","entry":{"target":"skill.fixture.observe"},"grants":[{"kind":"proficiency","entry":{"target":"skill.fixture.observe"}}]}
        ]);
        assert!(!rest_proficiency_compatible(
            &source, "training", &initial, &tool
        ));
    }
}
