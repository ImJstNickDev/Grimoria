use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    middleware,
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use grimoria_compendium::{
    builder::{BuilderInput, BuilderResult, Diagnostic, INVALID_ALLOCATION},
    check_text_encoding,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    catalog, language_permission, legacy_printing, performance,
    policy::{self, ArmorClassInput, GuidedEvaluation},
    profile, projection, storage,
    transcription::{self, Transcription, TranscriptionEvaluation},
};
use crate::platform::{
    Problem, Result,
    events::{audit, invalidate},
};

pub(super) fn routes() -> Router<PgPool> {
    let router = Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/builder/drafts",
            get(list).post(create),
        )
        .route(
            "/api/v1/campaigns/{campaign}/builder/drafts/{draft}",
            get(read).put(save),
        )
        .route(
            "/api/v1/campaigns/{campaign}/builder/drafts/{draft}/evaluate",
            post(preview).layer(Extension(std::sync::Arc::new(
                catalog::PreviewCache::default(),
            ))),
        )
        .route(
            "/api/v1/campaigns/{campaign}/builder/drafts/{draft}/activate",
            post(activate),
        );
    let router = if performance::enabled() {
        router.route_layer(middleware::from_fn(performance::timing))
    } else {
        router
    };
    router.route(
        "/api/v1/campaigns/{campaign}/builder/drafts/{draft}/provisional",
        delete(discard_provisional),
    )
}

type Tx<'a> = Transaction<'a, Postgres>;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Guided,
    Transcription,
}

impl Mode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Guided => "guided",
            Self::Transcription => "transcription",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Start {
    mode: Mode,
    name: Option<String>,
    legacy_character_id: Option<Uuid>,
    #[serde(default)]
    provisional: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Update {
    revision: i32,
    wizard_step: Option<WizardStep>,
    wizard_reached: Option<BTreeSet<WizardStep>>,
    multiclass: Option<bool>,
    name: String,
    target_level: Option<i16>,
    build: BuilderInput,
    #[serde(default)]
    policy: ArmorClassInput,
    transcription: Option<Transcription>,
}

#[derive(Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
enum WizardStep {
    Species,
    Lineage,
    Level,
    Class,
    Subclass,
    Background,
    Abilities,
    Features,
    Proficiencies,
    Options,
    Hp,
    Spells,
    Equipment,
    Profile,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Activate {
    revision: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Discard {
    revision: i32,
    discard_token: Uuid,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreatedDraft {
    #[serde(flatten)]
    draft: Draft,
    #[serde(skip_serializing_if = "Option::is_none")]
    discard_token: Option<Uuid>,
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub(super) struct Draft {
    pub(super) id: Uuid,
    wizard_step: Option<String>,
    wizard_reached: Option<Value>,
    multiclass: Option<bool>,
    pub(super) account_id: Uuid,
    pub(super) mode: String,
    name: String,
    target_level: i16,
    pub(super) revision: i32,
    pub(super) build: Value,
    pub(super) policy: Value,
    transcription: Option<Value>,
    legacy_character_id: Option<Uuid>,
    pub(super) character_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
    #[sqlx(skip)]
    evaluation: Option<GuidedEvaluation>,
}

#[derive(Serialize)]
struct DraftList {
    drafts: Vec<Draft>,
}

#[derive(Serialize)]
struct Preview {
    evaluation: Option<GuidedEvaluation>,
}

fn normalize_name(value: &str) -> Result<String> {
    let value = value.trim();
    if value.chars().count() > 100 || value.chars().any(char::is_control) {
        return Err(Problem::bad(
            "Il nome deve contenere al massimo 100 caratteri.",
        ));
    }
    Ok(value.into())
}

fn revision_conflict() -> Problem {
    Problem::conflict("La bozza è cambiata. Riaprila prima di continuare.")
}

pub(super) async fn get_draft(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
    is_dm: bool,
    draft: Uuid,
    write: bool,
) -> Result<Draft> {
    let _phase = performance::phase("draft_read");
    let query = if write {
        "SELECT * FROM grimoria.builder_drafts WHERE campaign_id=$1 AND id=$2 AND ($4 OR account_id=$3) FOR UPDATE"
    } else {
        "SELECT * FROM grimoria.builder_drafts WHERE campaign_id=$1 AND id=$2 AND ($4 OR account_id=$3) FOR SHARE"
    };
    Ok(sqlx::query_as(query)
        .bind(campaign)
        .bind(draft)
        .bind(account)
        .bind(is_dm)
        .fetch_one(&mut **tx)
        .await?)
}

async fn list(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<DraftList>> {
    let (mut tx, viewer) = storage::context(&pool, &headers, campaign).await?;
    let drafts = sqlx::query_as(
        "SELECT id,account_id,mode,name,target_level,wizard_step,wizard_reached,multiclass,revision,
           '{}'::jsonb AS build,'{}'::jsonb AS policy,
           NULL::jsonb AS transcription,legacy_character_id,character_id,updated_at
        FROM grimoria.builder_drafts WHERE campaign_id=$1 AND ($3 OR account_id=$2) ORDER BY updated_at DESC,id",
    )
    .bind(campaign)
    .bind(viewer.account)
    .bind(viewer.is_dm)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(DraftList { drafts }))
}

async fn legacy_target(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
    character: Uuid,
) -> Result<String> {
    let name = sqlx::query_scalar(
        "SELECT name FROM grimoria.characters
        WHERE campaign_id=$1 AND account_id=$2 AND id=$3 AND status<>'archived' FOR UPDATE",
    )
    .bind(campaign)
    .bind(account)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?;
    let has_sheet: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM grimoria.character_sheets WHERE character_id=$1)",
    )
    .bind(character)
    .fetch_one(&mut **tx)
    .await?;
    if has_sheet {
        return Err(Problem::conflict("Il personaggio ha già una scheda."));
    }
    Ok(name)
}

async fn create(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<Start>,
) -> Result<(StatusCode, Json<CreatedDraft>)> {
    let (mut tx, viewer) = storage::context(&pool, &headers, campaign).await?;
    if viewer.is_dm {
        return Err(Problem::forbidden());
    }
    if input.provisional && !matches!(input.mode, Mode::Guided) {
        return Err(Problem::bad(
            "Solo una bozza guidata può essere provvisoria.",
        ));
    }
    let legacy_name = if let Some(character) = input.legacy_character_id {
        legacy_target(&mut tx, campaign, viewer.account, character).await?
    } else {
        String::new()
    };
    let name = normalize_name(input.name.as_deref().unwrap_or(&legacy_name))?;
    let discard_token = input.provisional.then(Uuid::new_v4);
    let draft = sqlx::query_as("INSERT INTO grimoria.builder_drafts (id,campaign_id,account_id,mode,name,legacy_character_id,discard_token)
        VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING *")
        .bind(Uuid::new_v4())
        .bind(campaign)
        .bind(viewer.account)
        .bind(input.mode.as_str())
        .bind(name)
        .bind(input.legacy_character_id)
        .bind(discard_token)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedDraft {
            draft,
            discard_token,
        }),
    ))
}

async fn discard_provisional(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Discard>,
) -> Result<StatusCode> {
    let (mut tx, viewer) = storage::context(&pool, &headers, campaign).await?;
    if viewer.is_dm {
        return Err(Problem::forbidden());
    }
    let target: Option<(String, i32, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT mode,revision,character_id,discard_token FROM grimoria.builder_drafts
         WHERE campaign_id=$1 AND id=$2 AND account_id=$3 FOR UPDATE",
    )
    .bind(campaign)
    .bind(id)
    .bind(viewer.account)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((mode, revision, character, token)) = target {
        if mode != "guided" || token != Some(input.discard_token) {
            return Err(Problem::missing());
        }
        // Every save, activation and DM override increments the original draft revision.
        if revision != 1 || revision != input.revision || character.is_some() {
            return Err(revision_conflict());
        }
        sqlx::query("DELETE FROM grimoria.builder_drafts WHERE id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    // An absent draft includes replay of a committed discard and drafts outside the actor's scope.
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn read(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Draft>> {
    let (mut tx, viewer) = storage::context(&pool, &headers, campaign).await?;
    let mut draft = get_draft(&mut tx, campaign, viewer.account, viewer.is_dm, id, false).await?;
    if draft.mode == "guided" && draft.character_id.is_none() {
        let build = deserialize(&draft.build)?;
        let policy = deserialize(&draft.policy)?;
        let evaluation = evaluate_guided(&mut tx, campaign, &draft, &build, &policy).await?;
        draft.build["choices"] = storage::serialize(&evaluation.result.retained_choices)?;
        draft.build["replacements"] = storage::serialize(&evaluation.result.retained_replacements)?;
        let keep_tokens = matches_origin_ability_tokens(&build, &evaluation.result);
        if let Some(build) = draft.build.as_object_mut() {
            build.remove("originAbilityAllocation");
            if !keep_tokens {
                build.remove("originAbilityTokens");
            }
        }
        if let Some(allocation) = &evaluation.result.draft_origin_ability_allocation {
            draft.build["originAbilityAllocation"] = storage::serialize(allocation)?;
        }
        draft.evaluation = Some(evaluation);
    }
    redact_draft(&mut tx, campaign, &viewer, &mut draft).await?;
    tx.commit().await?;
    Ok(Json(draft))
}

async fn redact_draft(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    viewer: &storage::Viewer,
    draft: &mut Draft,
) -> Result<()> {
    let profile = profile::take_from_build(&mut draft.build);
    let projection = projection::visible(
        tx,
        campaign,
        viewer.account,
        viewer.is_dm,
        None,
        std::iter::once(&draft.build).chain(draft.transcription.iter()),
        &[],
    )
    .await?;
    projection.redact(&mut draft.build);
    if draft.build["background"].is_null()
        && let Some(build) = draft.build.as_object_mut()
    {
        build.remove("originAbilityTokens");
    }
    if let Some(profile) = profile {
        draft.build["profile"] = profile;
    }
    if let Some(state) = &mut draft.transcription {
        projection.redact(state);
    }
    // Finalized drafts have no live evaluation with which to validate bare option IDs.
    if projection.restricts_entries() && draft.evaluation.is_none() {
        draft.build["choices"] = Value::Object(Default::default());
        draft.build["replacements"] = Value::Object(Default::default());
    }
    Ok(())
}

pub(super) fn deserialize<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T> {
    serde_json::from_value(value.clone()).map_err(|_| Problem::internal())
}

fn validate_body(value: impl Serialize) -> Result<Value> {
    let value = storage::serialize(value)?;
    check_text_encoding(&value)
        .map_err(|_| Problem::bad("Il testo contiene un carattere non valido."))?;
    Ok(value)
}

fn prepare_update(draft: &mut Draft, input: &mut Update) -> Result<()> {
    let _phase = performance::phase("draft_input");
    if draft.character_id.is_some() || draft.revision != input.revision {
        return Err(revision_conflict());
    }
    if draft.mode == "guided" && input.transcription.is_some() {
        return Err(Problem::bad("Questa bozza usa la creazione guidata."));
    }
    if draft.mode != "guided"
        && (input.wizard_step.is_some()
            || input.wizard_reached.is_some()
            || input.multiclass.is_some())
    {
        return Err(Problem::bad("La tappa appartiene alla creazione guidata."));
    }
    if draft.mode == "transcription"
        && (input.build.origin_ability_allocation.is_some()
            || !input.build.origin_ability_tokens.is_empty())
    {
        return Err(Problem::bad(
            "Gli aumenti d’origine appartengono alla creazione guidata.",
        ));
    }
    if draft.mode == "transcription" && !input.build.purchases.is_empty() {
        return Err(Problem::bad(
            "Registra nella trascrizione l’inventario e le monete già posseduti.",
        ));
    }
    if input.build.classes.len() > 20 {
        return Err(Problem::bad(
            "Il personaggio può avere al massimo 20 livelli di classe.",
        ));
    }
    if let Some(transcription) = &input.transcription {
        transcription.validate_proficiency_ranks()?;
    }
    draft.name = normalize_name(&input.name)?;
    draft.target_level = input
        .transcription
        .as_ref()
        .map(|state| i16::from(state.level))
        .or(input.target_level)
        .unwrap_or_else(|| input.build.classes.len().max(1) as i16);
    if !(1..=20).contains(&draft.target_level) {
        return Err(Problem::bad(
            "Il livello iniziale deve essere compreso tra 1 e 20.",
        ));
    }
    profile::normalize(&mut input.build)
}

async fn evaluate_guided(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    draft: &Draft,
    build: &BuilderInput,
    input: &ArmorClassInput,
) -> Result<GuidedEvaluation> {
    let catalog = guided_catalog(tx, campaign, draft).await?;
    guided_evaluation(tx, campaign, draft, build, input, &catalog).await
}

pub(super) async fn guided_catalog(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    draft: &Draft,
) -> Result<catalog::ResolvedCatalog> {
    let printings = legacy_printing::permitted(
        tx,
        campaign,
        draft.account_id,
        legacy_printing::Target::Draft(draft.id),
    )
    .await?;
    if printings.is_empty() {
        catalog::active(tx, campaign, draft.account_id, false).await
    } else {
        catalog::for_legacy_printings(tx, campaign, draft.account_id, None, &printings).await
    }
}

pub(super) async fn guided_evaluation(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    draft: &Draft,
    build: &BuilderInput,
    input: &ArmorClassInput,
    catalog: &catalog::ResolvedCatalog,
) -> Result<GuidedEvaluation> {
    let saved: BuilderInput = deserialize(&draft.build)?;
    let mut build = build.clone();
    build.language_choice_permissions =
        language_permission::permitted(tx, campaign, draft.account_id, draft.id, catalog).await?;
    let mut evaluation =
        policy::evaluate(tx, campaign, draft.id, catalog, &build, input, &saved).await?;
    if draft.name.is_empty() {
        evaluation.result.complete = false;
        evaluation.result.issues.push(Diagnostic::new(
            "/name",
            "missing_name",
            "Indica il nome del personaggio.",
        ));
    }
    if build.classes.len() != draft.target_level as usize {
        evaluation.result.complete = false;
        evaluation.result.issues.push(Diagnostic::new(
            "/classes",
            "incomplete_levels",
            "Indica una classe per ciascun livello iniziale.",
        ));
    }
    Ok(evaluation)
}

fn matches_origin_ability_tokens(build: &BuilderInput, result: &BuilderResult) -> bool {
    let Some(plan) = result.origin_ability_plan.as_ref().filter(|plan| {
        build.background.as_ref() == Some(&plan.source) && !build.origin_ability_tokens.is_empty()
    }) else {
        return false;
    };
    let mut increases = BTreeMap::new();
    for ability in build.origin_ability_tokens.values() {
        *increases.entry(ability.clone()).or_insert(0) += 1;
    }
    if let Some(partial) = &result.draft_origin_ability_allocation {
        return partial.source == plan.source && partial.increases == increases;
    }
    plan.combinations.iter().any(|combination| {
        combination.increases == increases
            && combination
                .choices
                .iter()
                .all(|(id, selection)| result.retained_choices.get(id) == Some(selection))
    })
}

async fn preview(
    State(pool): State<PgPool>,
    Extension(cache): Extension<Arc<catalog::PreviewCache>>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(mut input): Json<Update>,
) -> Result<Response> {
    let (mut tx, viewer) = storage::context(&pool, &headers, campaign).await?;
    crate::platform::catalog::provenance::ensure_safe(&mut tx, campaign).await?;
    let mut draft = get_draft(&mut tx, campaign, viewer.account, false, id, false).await?;
    prepare_update(&mut draft, &mut input)?;
    let evaluation = if draft.mode != "guided" {
        None
    } else if draft.legacy_character_id.is_some() {
        Some(evaluate_guided(&mut tx, campaign, &draft, &input.build, &input.policy).await?)
    } else {
        let printings = legacy_printing::permitted(
            &mut tx,
            campaign,
            draft.account_id,
            legacy_printing::Target::Draft(draft.id),
        )
        .await?;
        let catalog = if printings.is_empty() {
            cache.resolve(&mut tx, campaign, draft.account_id).await?
        } else {
            Arc::new(
                catalog::for_legacy_printings(
                    &mut tx,
                    campaign,
                    draft.account_id,
                    None,
                    &printings,
                )
                .await?,
            )
        };
        Some(
            guided_evaluation(
                &mut tx,
                campaign,
                &draft,
                &input.build,
                &input.policy,
                &catalog,
            )
            .await?,
        )
    };
    let commit = performance::phase("commit");
    tx.commit().await?;
    drop(commit);
    let _encode = performance::phase("encode");
    Ok(Json(Preview { evaluation }).into_response())
}

fn saved_wizard_reached(
    draft: &Draft,
    requested: Option<BTreeSet<WizardStep>>,
    build: &BuilderInput,
    evaluation: Option<&GuidedEvaluation>,
) -> Result<Option<Value>> {
    let mut reached: BTreeSet<WizardStep> = match (requested, &draft.wizard_reached) {
        (Some(reached), _) => reached,
        (None, Some(previous)) => {
            let mut reached: BTreeSet<WizardStep> = deserialize(previous)?;
            let previous: BuilderInput = deserialize(&draft.build)?;
            if previous.species != build.species {
                reached.remove(&WizardStep::Lineage);
            }
            if previous.classes != build.classes {
                reached.remove(&WizardStep::Subclass);
            }
            reached
        }
        (None, None) => return Ok(None),
    };
    if let Some(evaluation) = evaluation {
        if !evaluation
            .result
            .choices
            .iter()
            .any(|choice| choice.lineage)
        {
            reached.remove(&WizardStep::Lineage);
        }
        if !evaluation
            .result
            .choices
            .iter()
            .any(|choice| choice.subclass)
        {
            reached.remove(&WizardStep::Subclass);
        }
    }
    storage::serialize(reached).map(Some)
}

async fn save(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(mut input): Json<Update>,
) -> Result<Json<Draft>> {
    let (mut tx, viewer) = storage::context(&pool, &headers, campaign).await?;
    crate::platform::catalog::provenance::ensure_safe(&mut tx, campaign).await?;
    let mut draft = get_draft(&mut tx, campaign, viewer.account, false, id, true).await?;
    prepare_update(&mut draft, &mut input)?;
    let evaluation = if draft.mode == "guided" {
        let catalog = guided_catalog(&mut tx, campaign, &draft).await?;
        let evaluation = guided_evaluation(
            &mut tx,
            campaign,
            &draft,
            &input.build,
            &input.policy,
            &catalog,
        )
        .await?;
        if let Some(issue) = evaluation
            .result
            .issues
            .iter()
            .find(|issue| issue.code == policy::BACKGROUND_NOT_SELECTABLE)
        {
            return Err(Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                policy::BACKGROUND_NOT_SELECTABLE,
                &issue.message,
            ));
        }
        if let Some(issue) = evaluation
            .result
            .issues
            .iter()
            .find(|issue| issue.code == INVALID_ALLOCATION)
        {
            return Err(Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                INVALID_ALLOCATION,
                &issue.message,
            ));
        }
        if input.build.choices == evaluation.result.retained_choices
            && input.build.replacements == evaluation.result.retained_replacements
        {
            Some(evaluation)
        } else {
            let origin_choices_need_review = evaluation.result.origin_choices_need_review;
            input.build.choices = evaluation.result.retained_choices;
            input.build.replacements = evaluation.result.retained_replacements;
            let mut retained = guided_evaluation(
                &mut tx,
                campaign,
                &draft,
                &input.build,
                &input.policy,
                &catalog,
            )
            .await?;
            retained.result.origin_choices_need_review |= origin_choices_need_review;
            Some(retained)
        }
    } else {
        None
    };
    input.build.origin_ability_allocation = evaluation
        .as_ref()
        .and_then(|evaluation| evaluation.result.draft_origin_ability_allocation.clone());
    if !evaluation
        .as_ref()
        .is_some_and(|evaluation| matches_origin_ability_tokens(&input.build, &evaluation.result))
    {
        input.build.origin_ability_tokens.clear();
    }
    let reached = saved_wizard_reached(
        &draft,
        input.wizard_reached,
        &input.build,
        evaluation.as_ref(),
    )?;
    let build = validate_body(input.build)?;
    let policy = validate_body(input.policy)?;
    let transcription = input.transcription.map(validate_body).transpose()?;
    let step = input.wizard_step.map(storage::serialize).transpose()?;
    let mut saved: Draft = sqlx::query_as(
        "UPDATE grimoria.builder_drafts SET name=$4,target_level=$5,build=$6,policy=$7,
        transcription=$8,wizard_step=COALESCE($9,wizard_step),multiclass=COALESCE($10,multiclass),
        wizard_reached=$11,revision=revision+1,updated_at=clock_timestamp()
        WHERE campaign_id=$1 AND id=$2 AND revision=$3 AND character_id IS NULL RETURNING *",
    )
    .bind(campaign)
    .bind(id)
    .bind(input.revision)
    .bind(draft.name)
    .bind(draft.target_level)
    .bind(build)
    .bind(policy)
    .bind(transcription)
    .bind(step.as_ref().and_then(Value::as_str))
    .bind(input.multiclass)
    .bind(reached)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(revision_conflict)?;
    saved.evaluation = evaluation;
    redact_draft(&mut tx, campaign, &viewer, &mut saved).await?;
    tx.commit().await?;
    Ok(Json(saved))
}

async fn activate(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Activate>,
) -> Result<(StatusCode, Json<storage::Sheet>)> {
    let (mut tx, viewer) = storage::context(&pool, &headers, campaign).await?;
    crate::platform::catalog::provenance::ensure_safe(&mut tx, campaign).await?;
    if viewer.is_dm {
        return Err(Problem::forbidden());
    }
    let mut draft = get_draft(&mut tx, campaign, viewer.account, false, id, true).await?;
    if draft.character_id.is_some() || draft.revision != input.revision {
        return Err(revision_conflict());
    }
    if draft.name.is_empty() {
        return Err(Problem::bad("Indica il nome del personaggio."));
    }
    let build: BuilderInput = deserialize(&draft.build)?;
    let mut acquired_languages = BTreeSet::new();
    let (catalog, finalization) = if draft.mode == "transcription" {
        let transcription: Transcription = deserialize(
            draft
                .transcription
                .as_ref()
                .ok_or_else(|| Problem::bad("Inserisci lo stato della scheda trascritta."))?,
        )?;
        let requested = transcription::requested_references(&transcription, &build);
        let catalog =
            catalog::active_for(&mut tx, campaign, viewer.account, false, &requested).await?;
        let finalization = transcription::evaluate(&transcription, &build, &catalog)?;
        (catalog, finalization)
    } else {
        let catalog = guided_catalog(&mut tx, campaign, &draft).await?;
        let policy = deserialize(&draft.policy)?;
        let mut evaluation =
            guided_evaluation(&mut tx, campaign, &draft, &build, &policy, &catalog).await?;
        if !evaluation.result.complete {
            return Err(Problem::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "incomplete_character",
                "Completa le scelte e risolvi i requisiti della scheda prima di attivarla.",
            ));
        }
        draft.build["choices"] = storage::serialize(&evaluation.result.retained_choices)?;
        draft.build["replacements"] = storage::serialize(&evaluation.result.retained_replacements)?;
        if let Some(build) = draft.build.as_object_mut() {
            build.remove("originAbilityAllocation");
            build.remove("originAbilityTokens");
        }
        evaluation.result.origin_ability_plan = None;
        acquired_languages = std::mem::take(&mut evaluation.result.acquired_language_choices);
        let finalization = TranscriptionEvaluation {
            state: super::initial_state::guided(draft.target_level, &evaluation.result, &catalog)?,
            references: evaluation.result.references.clone(),
            evaluation: Some(storage::serialize(evaluation)?),
        };
        (catalog, finalization)
    };
    let character = if let Some(character) = draft.legacy_character_id {
        legacy_target(&mut tx, campaign, viewer.account, character).await?;
        sqlx::query("UPDATE grimoria.characters SET name=$2,status='active' WHERE id=$1")
            .bind(character)
            .bind(&draft.name)
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                if error
                    .as_database_error()
                    .and_then(|database| database.constraint())
                    == Some("characters_one_active")
                {
                    active_slot_conflict()
                } else {
                    error.into()
                }
            })?;
        character
    } else {
        insert_active(&mut tx, campaign, viewer.account, &draft.name).await?
    };
    let mut activation = json!({"draftId":id,"legacy":draft.legacy_character_id.is_some()});
    if !build.purchases.is_empty()
        && let Some(shop) = finalization
            .evaluation
            .as_ref()
            .and_then(|evaluation| evaluation.get("shop"))
    {
        activation["startingShop"] = shop.clone();
    }
    sqlx::query("INSERT INTO grimoria.character_sheets
        (character_id,campaign_id,account_id,mode,build,state,evaluation) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(character).bind(campaign).bind(viewer.account).bind(&draft.mode).bind(&draft.build)
        .bind(&finalization.state).bind(finalization.evaluation).execute(&mut *tx).await?;
    language_permission::record_acquisition(
        &mut tx,
        campaign,
        draft.account_id,
        id,
        character,
        &catalog,
        &acquired_languages,
    )
    .await?;
    for reference in finalization.references {
        let entry = catalog
            .find_new_pin(&reference)
            .ok_or_else(Problem::internal)?;
        storage::pin(&mut tx, campaign, viewer.account, character, entry).await?;
    }
    crate::platform::game::equipment::seed(
        &mut tx,
        campaign,
        character,
        &finalization.state,
        &draft.build,
    )
    .await?;
    sqlx::query("UPDATE grimoria.builder_drafts SET character_id=$2,revision=revision+1,updated_at=clock_timestamp()
        WHERE id=$1").bind(id).bind(character).execute(&mut *tx).await?;
    storage::append_history(
        &mut tx,
        campaign,
        character,
        1,
        viewer.account,
        "activated",
        activation,
    )
    .await?;
    audit(
        &mut tx,
        viewer.account,
        Some(campaign),
        "character.sheet.activated",
        character,
    )
    .await?;
    invalidate(&mut tx, campaign).await?;
    let sheet = storage::sheet(&mut tx, campaign, viewer.account, false, character).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(sheet)))
}

async fn insert_active(tx: &mut Tx<'_>, campaign: Uuid, owner: Uuid, name: &str) -> Result<Uuid> {
    sqlx::query_scalar("INSERT INTO grimoria.characters (id,campaign_id,account_id,name,status)
        VALUES ($1,$2,$3,$4,'active') ON CONFLICT (campaign_id,account_id) WHERE status='active' DO NOTHING RETURNING id")
        .bind(Uuid::new_v4()).bind(campaign).bind(owner).bind(name).fetch_optional(&mut **tx).await?
        .ok_or_else(active_slot_conflict)
}

fn active_slot_conflict() -> Problem {
    Problem::conflict("Hai già un personaggio attivo in questa campagna.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wizard_reached_accepts_legacy_updates_and_validates_step_ids() {
        let legacy = json!({"revision": 1, "name": "", "build": {}, "wizardStep": "species"});
        let update: Update = serde_json::from_value(legacy.clone()).unwrap();
        assert!(update.wizard_reached.is_none());

        let mut current = legacy;
        current["wizardReached"] = json!(["class", "species", "class"]);
        let update: Update = serde_json::from_value(current.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(update.wizard_reached).unwrap(),
            json!(["species", "class"])
        );

        current["wizardReached"] = json!(["unrecognized"]);
        assert!(serde_json::from_value::<Update>(current).is_err());
    }
}
