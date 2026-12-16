use std::collections::BTreeSet;

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use grimoria_compendium::builder::{
    BuilderInput, BuilderResult, DerivedValue, Diagnostic, EntryRef, OriginRules,
    evaluate_advancement, evaluate_draft as evaluate_build, guided_background_issue,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{FromRow, PgPool, Postgres, Transaction, types::Json as DbJson};
use uuid::Uuid;

use super::{
    catalog::{self, ResolvedCatalog},
    storage,
    transcription::Transcription,
};
use crate::platform::{
    Problem, Result, auth, campaigns,
    events::{audit, invalidate, invalidate_for},
    options::require_module_tx,
};

const ARMOR_CLASS: &str = "armor.class";
const ARMOR_RULE: &str = "La Classe Armatura senza protezioni parte da 10 più il modificatore di Destrezza. L’equipaggiamento e le regole del personaggio possono cambiarla.";
pub(super) const BACKGROUND_NOT_SELECTABLE: &str = "guided_background_unavailable";

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/builder/policy/armor-class",
            get(get_policy).put(put_policy),
        )
        .route(
            "/api/v1/campaigns/{campaign}/builder/drafts/{draft}/overrides",
            get(get_overrides).post(post_override),
        )
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Manual,
    Assisted,
    Automatic,
}

impl Mode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Assisted => "assisted",
            Self::Automatic => "automatic",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    mode: Mode,
}

async fn campaign_rules(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
) -> Result<(Mode, bool)> {
    let (armor_mode, legacy_asi_feats): (Option<String>, bool) = sqlx::query_as(
        "SELECT (SELECT mode FROM grimoria.builder_policies WHERE campaign_id=$1 AND mechanic='armor-class'),
                COALESCE((SELECT legacy_asi_feats FROM grimoria.game_campaign_policies WHERE campaign_id=$1), false)",
    )
    .bind(campaign)
    .fetch_one(&mut **tx)
    .await?;
    let mode = match armor_mode.as_deref() {
        Some("manual") => Mode::Manual,
        Some("assisted") => Mode::Assisted,
        Some("automatic") | None => Mode::Automatic,
        _ => return Err(Problem::internal()),
    };
    Ok((mode, legacy_asi_feats))
}

fn require_dm(is_dm: bool) -> Result<()> {
    if is_dm {
        Ok(())
    } else {
        Err(Problem::forbidden())
    }
}

async fn get_policy(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Policy>> {
    let (mut tx, viewer) = storage::context(&db, &headers, campaign).await?;
    require_dm(viewer.is_dm)?;
    let (mode, _) = campaign_rules(&mut tx, campaign).await?;
    tx.commit().await?;
    Ok(Json(Policy { mode }))
}

async fn put_policy(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    input: std::result::Result<Json<Policy>, JsonRejection>,
) -> Result<Json<Policy>> {
    let mut tx = db.begin().await?;
    let actor = auth::authenticate_in(&mut tx, &headers).await?;
    // Take the campaign write lock before role_in takes its shared lock. Reads
    // and activation then use one policy throughout their transaction.
    sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM grimoria.campaigns WHERE id=$1 FOR NO KEY UPDATE",
    )
    .bind(campaign)
    .fetch_one(&mut *tx)
    .await?;
    require_dm(campaigns::role_in(&mut tx, campaign, actor.id).await? == "dm")?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    let Json(input) =
        input.map_err(|_| Problem::bad("Scegli una modalità di automazione valida."))?;
    if campaign_rules(&mut tx, campaign).await?.0 != input.mode {
        sqlx::query(
            "INSERT INTO grimoria.builder_policies(campaign_id,mechanic,mode)
             VALUES($1,'armor-class',$2)
             ON CONFLICT(campaign_id,mechanic) DO UPDATE SET mode=EXCLUDED.mode",
        )
        .bind(campaign)
        .bind(input.mode.as_str())
        .execute(&mut *tx)
        .await?;
        audit(
            &mut tx,
            actor.id,
            Some(campaign),
            "builder.policy.armor_class_changed",
            campaign,
        )
        .await?;
        invalidate(&mut tx, campaign).await?;
    }
    tx.commit().await?;
    Ok(Json(input))
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub(super) struct ArmorClassInput {
    pub armor_class: Option<i32>,
    pub accept_armor_class_suggestion: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ArmorClassPolicy {
    mode: Mode,
    rule: &'static str,
    suggested_value: Option<f64>,
    pub applied_value: Option<f64>,
    corrected: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GuidedEvaluation {
    #[serde(flatten)]
    pub result: BuilderResult,
    pub armor_class_policy: ArmorClassPolicy,
}

pub(super) struct PolicyContext {
    mode: Mode,
    legacy_asi_feats: bool,
    input: ArmorClassInput,
    correction: Option<i32>,
    waivers: BTreeSet<(Uuid, EntryRef)>,
    pub baseline: u8,
    origin_rules: OriginRules,
}

impl PolicyContext {
    pub(super) fn prepare(&self, build: &BuilderInput, catalog: &ResolvedCatalog) -> BuilderInput {
        let mut prepared = build.clone();
        prepared.origin_rules = self.origin_rules;
        prepared.legacy_asi_feats = self.legacy_asi_feats;
        prepared
            .legacy_feat_printing_overrides
            .clone_from(&catalog.legacy_printing_overrides);
        prepared
            .historical_references
            .extend(catalog.pinned_creation_language_rules().cloned());
        prepared.overrides.clear();
        prepared.prerequisite_waivers = self
            .waivers
            .iter()
            .filter_map(|(release_id, reference)| {
                // Campaign and instance packs can have identical public keys. A
                // waiver applies only to the release authorized in the audit.
                catalog
                    .find(reference)
                    .filter(|entry| entry.release_id == *release_id)
                    .map(|_| reference.clone())
            })
            .collect();
        if self.mode == Mode::Automatic
            && let Some(value) = self.correction
        {
            prepared
                .overrides
                .insert(ARMOR_CLASS.into(), f64::from(value));
        }
        prepared
    }

    pub(super) fn finish(&self, mut result: BuilderResult) -> GuidedEvaluation {
        let stats = &mut result.stats.values;
        let calculated = stats.get(ARMOR_CLASS).map(|stat| stat.value);
        match self.mode {
            Mode::Manual => {
                stats.remove(ARMOR_CLASS);
                if let Some(value) = self.input.armor_class.map(f64::from) {
                    stats.insert(ARMOR_CLASS.into(), explicit_armor_class(value));
                }
            }
            Mode::Assisted => {
                if !self.input.accept_armor_class_suggestion {
                    stats.remove(ARMOR_CLASS);
                }
            }
            Mode::Automatic => {
                if let Some(value) = self.correction.map(f64::from) {
                    stats
                        .entry(ARMOR_CLASS.into())
                        .or_insert_with(|| DerivedValue {
                            override_value: Some(value),
                            ..explicit_armor_class(value)
                        });
                }
            }
        }
        GuidedEvaluation {
            armor_class_policy: ArmorClassPolicy {
                mode: self.mode,
                rule: ARMOR_RULE,
                suggested_value: if self.mode == Mode::Assisted {
                    calculated
                } else {
                    None
                },
                applied_value: stats.get(ARMOR_CLASS).map(|stat| stat.value),
                corrected: self.mode == Mode::Automatic && self.correction.is_some(),
            },
            result,
        }
    }
}

fn explicit_armor_class(value: f64) -> DerivedValue {
    DerivedValue {
        base: value,
        value,
        unit: None,
        contributions: Vec::new(),
        override_value: None,
    }
}

async fn load_context(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    draft: Option<Uuid>,
    input: ArmorClassInput,
    baseline: u8,
) -> Result<PolicyContext> {
    let (mode, legacy_asi_feats) = campaign_rules(tx, campaign).await?;
    let mut context = PolicyContext {
        mode,
        legacy_asi_feats,
        input,
        correction: None,
        waivers: BTreeSet::new(),
        baseline,
        origin_rules: OriginRules::Historical,
    };
    if let Some(draft) = draft {
        for item in recorded(tx, campaign, draft).await? {
            match item.action {
                Action::FeatPrerequisite { feat_ref } => {
                    let release_id = item.feat_release_id.ok_or_else(Problem::internal)?;
                    context.waivers.insert((release_id, feat_ref));
                }
                Action::ArmorClass { value } => {
                    context.correction.get_or_insert(value);
                }
            }
        }
    }
    Ok(context)
}

pub(super) async fn evaluate(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    draft: Uuid,
    catalog: &ResolvedCatalog,
    build: &BuilderInput,
    input: &ArmorClassInput,
    saved: &BuilderInput,
) -> Result<GuidedEvaluation> {
    let policy = super::performance::phase("policy");
    let mut context = load_context(tx, campaign, Some(draft), input.clone(), 0).await?;
    let ruleset: Option<String> = sqlx::query_scalar(
        "SELECT ruleset FROM grimoria.campaign_catalog_locks WHERE campaign_id=$1",
    )
    .bind(campaign)
    .fetch_optional(&mut **tx)
    .await?;
    if ruleset.as_deref() == Some("2024") {
        context.origin_rules = OriginRules::Compatibility2024;
    }
    drop(policy);
    let rule_input = super::performance::phase("rule_input");
    let entries = catalog.entries();
    let mut prepared = context.prepare(build, catalog);
    let background_issue = prepared.background.as_ref().and_then(|reference| {
        let Some(entry) = catalog.find_active(reference).filter(|entry| entry.engine.kind == "background") else {
            return Some("Il background non è disponibile. Il Dungeon Master può verificare i manuali attivi.");
        };
        let row = &entry.engine;
        if context.origin_rules != OriginRules::Compatibility2024
            || (row.edition == "2014" && saved.background.as_ref() == Some(reference))
        {
            return None;
        }
        guided_background_issue(&row.edition, row.homebrew, &row.data)
    });
    if background_issue.is_some() {
        prepared.background = None;
    }
    drop(rule_input);
    let _rules = super::performance::phase("rules");
    let mut result = evaluate_build(
        &entries,
        &prepared,
        saved.origin_ability_allocation.as_ref(),
    );
    for choice in result
        .choices
        .iter_mut()
        .filter(|choice| choice.subclass || choice.lineage || choice.skill_or_tool_proficiency)
    {
        for option in &mut choice.options {
            if let Some(entry) = option
                .entry
                .as_ref()
                .and_then(|reference| catalog.find(reference))
            {
                let metadata = &entry.metadata;
                option.source = Some(metadata.source.clone());
                option.source_name = Some(metadata.source_name.clone());
                option.edition = Some(metadata.edition.clone());
                option.family = Some(metadata.family.clone());
                option.historical = !entry.engine.selectable;
                if choice.lineage && entry.thumbnail {
                    option.thumbnail_url = Some(format!(
                        "/api/v1/campaigns/{campaign}/catalog/entries/{}/thumbnail?releaseId={}&revision={}",
                        metadata.reference.entry_id, entry.release_id, metadata.reference.revision
                    ));
                }
            }
        }
    }
    if let Some(message) = background_issue {
        result.complete = false;
        result
            .issues
            .retain(|issue| issue.path != "/background" || issue.code != "required");
        result.issues.push(Diagnostic::new(
            "/background",
            BACKGROUND_NOT_SELECTABLE,
            message,
        ));
    }
    Ok(context.finish(result))
}

pub(super) async fn sheet_context(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    character: Uuid,
    stored_origin_rules: Option<&str>,
) -> Result<PolicyContext> {
    let origin: Option<(Uuid, DbJson<ArmorClassInput>, Option<DbJson<Transcription>>)> = sqlx::query_as(
        "SELECT id,policy,transcription FROM grimoria.builder_drafts WHERE campaign_id=$1 AND character_id=$2",
    )
    .bind(campaign)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?;
    let (draft, input, baseline) = match origin {
        Some((id, DbJson(input), transcription)) => (
            Some(id),
            input,
            transcription.map_or(0, |DbJson(transcription)| transcription.level),
        ),
        None => (None, ArmorClassInput::default(), 0),
    };
    let mut context = load_context(tx, campaign, draft, input, baseline).await?;
    // The marker is written with the activation result. Earlier sheets keep
    // their original mechanics during advancement and release migration.
    if stored_origin_rules == Some("2024") {
        context.origin_rules = OriginRules::Compatibility2024;
    }
    Ok(context)
}

pub(super) async fn evaluate_for_sheet(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    character: Uuid,
    catalog: &ResolvedCatalog,
    build: &BuilderInput,
    evaluation: Option<&Value>,
) -> Result<GuidedEvaluation> {
    let origin_rules = evaluation.and_then(|result| result["originRules"].as_str());
    let context = sheet_context(tx, campaign, character, origin_rules).await?;
    let mut prepared = context.prepare(build, catalog);
    // Migration replays the sheet's remapped choices without offering new benefits.
    prepared.acquired_language_choices =
        super::language_permission::acquired(tx, campaign, character, catalog).await?;
    for permission in &prepared.acquired_language_choices {
        prepared
            .historical_references
            .extend([permission.source.clone(), permission.language.clone()]);
    }
    prepared.legacy_asi_feats = false;
    prepared
        .confirmed_legacy_asi_choices
        .clone_from(&build.choices);
    Ok(context.finish(evaluate_advancement(
        &catalog.entries(),
        &prepared,
        context.baseline,
    )))
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum OverrideInput {
    FeatPrerequisite {
        revision: i32,
        reason: String,
        feat_ref: EntryRef,
    },
    ArmorClass {
        revision: i32,
        reason: String,
        value: i32,
    },
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
enum Action {
    FeatPrerequisite { feat_ref: EntryRef },
    ArmorClass { value: i32 },
}

impl OverrideInput {
    fn into_parts(self) -> (i32, String, Action) {
        match self {
            Self::FeatPrerequisite {
                revision,
                reason,
                feat_ref,
            } => (revision, reason, Action::FeatPrerequisite { feat_ref }),
            Self::ArmorClass {
                revision,
                reason,
                value,
            } => (revision, reason, Action::ArmorClass { value }),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordedOverride {
    id: Uuid,
    actor_id: Uuid,
    revision: i32,
    reason: String,
    #[serde(skip)]
    feat_release_id: Option<Uuid>,
    #[serde(flatten)]
    action: Action,
}

async fn recorded(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    draft: Uuid,
) -> Result<Vec<RecordedOverride>> {
    #[derive(FromRow)]
    struct Row {
        id: Uuid,
        actor_id: Uuid,
        draft_revision: i32,
        reason: String,
        armor_class: Option<i32>,
        feat_release_id: Option<Uuid>,
        feat_ref: Option<DbJson<EntryRef>>,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT o.id,o.actor_id,o.draft_revision,o.reason,o.armor_class,o.feat_release_id,
                CASE WHEN r.id IS NOT NULL THEN jsonb_build_object(
                    'packId',r.pack_id,'packVersion',r.version,'entryId',o.feat_entry_id,'revision',o.feat_revision
                ) END AS feat_ref
         FROM grimoria.builder_overrides o
         LEFT JOIN grimoria.catalog_releases r ON r.id=o.feat_release_id
         WHERE o.campaign_id=$1 AND o.draft_id=$2
         ORDER BY o.draft_revision DESC",
    )
    .bind(campaign)
    .bind(draft)
    .fetch_all(&mut **tx)
    .await?;
    rows.into_iter()
        .map(|row| {
            let action = match (row.armor_class, row.feat_ref) {
                (Some(value), None) => Action::ArmorClass { value },
                (None, Some(DbJson(feat_ref))) => Action::FeatPrerequisite { feat_ref },
                _ => return Err(Problem::internal()),
            };
            Ok(RecordedOverride {
                id: row.id,
                actor_id: row.actor_id,
                revision: row.draft_revision,
                reason: row.reason,
                feat_release_id: row.feat_release_id,
                action,
            })
        })
        .collect()
}

#[derive(FromRow)]
struct Draft {
    account_id: Uuid,
    revision: i32,
    character_id: Option<Uuid>,
}

async fn draft_scope(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    draft: Uuid,
    write: bool,
) -> Result<(Draft, bool)> {
    let query = if write {
        "SELECT account_id,revision,character_id FROM grimoria.builder_drafts
         WHERE campaign_id=$1 AND id=$2 AND mode='guided' FOR UPDATE"
    } else {
        "SELECT account_id,revision,character_id FROM grimoria.builder_drafts
         WHERE campaign_id=$1 AND id=$2 AND mode='guided' FOR SHARE"
    };
    let draft: Draft = sqlx::query_as(query)
        .bind(campaign)
        .bind(draft)
        .fetch_one(&mut **tx)
        .await?;
    let recipient_is_dm = campaigns::role_in(tx, campaign, draft.account_id).await? == "dm";
    Ok((draft, recipient_is_dm))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FeatOption {
    reference: EntryRef,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OverridePage {
    overrides: Vec<RecordedOverride>,
    feat_options: Vec<FeatOption>,
}

async fn get_overrides(
    State(db): State<PgPool>,
    Path((campaign, draft)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<OverridePage>> {
    let (mut tx, viewer) = storage::context(&db, &headers, campaign).await?;
    require_dm(viewer.is_dm)?;
    let (target, recipient_is_dm) = draft_scope(&mut tx, campaign, draft, false).await?;
    let overrides = recorded(&mut tx, campaign, draft).await?;
    let feat_options = if target.character_id.is_some() {
        Vec::new()
    } else {
        catalog::active(&mut tx, campaign, target.account_id, recipient_is_dm)
            .await?
            .entries()
            .into_iter()
            .filter(|entry| entry.kind == "feat" && entry.selectable)
            .map(|entry| FeatOption {
                reference: entry.reference,
                name: entry.name,
            })
            .collect()
    };
    tx.commit().await?;
    Ok(Json(OverridePage {
        overrides,
        feat_options,
    }))
}

async fn post_override(
    State(db): State<PgPool>,
    Path((campaign, draft)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<OverrideInput>, JsonRejection>,
) -> Result<(StatusCode, Json<RecordedOverride>)> {
    let (mut tx, viewer) = storage::context(&db, &headers, campaign).await?;
    require_dm(viewer.is_dm)?;
    let Json(input) = input.map_err(|_| Problem::bad("Verifica i dati della deroga."))?;
    let (revision, reason, action) = input.into_parts();
    let reason = reason.trim();
    if !(1..=1000).contains(&reason.chars().count()) || reason.contains('\0') {
        return Err(Problem::bad(
            "Inserisci una motivazione da 1 a 1000 caratteri.",
        ));
    }
    let (target, recipient_is_dm) = draft_scope(&mut tx, campaign, draft, true).await?;
    if target.character_id.is_some() {
        return Err(Problem::conflict("La bozza è già stata attivata."));
    }
    if target.revision != revision {
        return Err(Problem::conflict(
            "La bozza è cambiata. Riaprila per vedere la versione corrente.",
        ));
    }
    let (kind, feat_release, feat, armor_class) = match &action {
        Action::FeatPrerequisite { feat_ref } => {
            let catalog =
                catalog::active(&mut tx, campaign, target.account_id, recipient_is_dm).await?;
            let entry = catalog
                .find_active(feat_ref)
                .filter(|entry| entry.metadata.kind == "feat")
                .ok_or_else(Problem::missing)?;
            (
                "feat-prerequisite",
                Some(entry.release_id),
                Some(feat_ref),
                None,
            )
        }
        Action::ArmorClass { value } => {
            if campaign_rules(&mut tx, campaign).await?.0 != Mode::Automatic {
                return Err(Problem::conflict(
                    "La correzione della Classe Armatura richiede la modalità automatica.",
                ));
            }
            ("armor-class", None, None, Some(*value))
        }
    };
    let next_revision: i32 = sqlx::query_scalar(
        "UPDATE grimoria.builder_drafts SET revision=revision+1,updated_at=clock_timestamp()
         WHERE campaign_id=$1 AND id=$2 RETURNING revision",
    )
    .bind(campaign)
    .bind(draft)
    .fetch_one(&mut *tx)
    .await?;
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.builder_overrides
            (id,campaign_id,draft_id,account_id,actor_id,draft_revision,reason,kind,
             feat_release_id,feat_entry_id,feat_revision,armor_class)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
    )
    .bind(id)
    .bind(campaign)
    .bind(draft)
    .bind(target.account_id)
    .bind(viewer.account)
    .bind(next_revision)
    .bind(reason)
    .bind(kind)
    .bind(feat_release)
    .bind(feat.map(|reference| reference.entry_id.as_str()))
    .bind(feat.map(|reference| reference.revision))
    .bind(armor_class)
    .execute(&mut *tx)
    .await?;
    audit(
        &mut tx,
        viewer.account,
        Some(campaign),
        "builder.override.recorded",
        id,
    )
    .await?;
    invalidate_for(&mut tx, campaign, target.account_id).await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(RecordedOverride {
            id,
            actor_id: viewer.account,
            revision: next_revision,
            reason: reason.into(),
            feat_release_id: feat_release,
            action,
        }),
    ))
}
