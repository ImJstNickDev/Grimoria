use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::post,
};
use grimoria_compendium::builder::{
    AppliedGrant, AppliedReplacement, Benefit, BuilderInput, BuilderResult, evaluate_advancement,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{
    catalog::{self, Metadata, ResolvedCatalog},
    policy::{self, GuidedEvaluation},
    storage::{self, Sheet, Viewer},
    transcription,
};
use crate::platform::{
    Problem, Result,
    events::{audit, invalidate, invalidate_for},
};

type Tx<'a> = Transaction<'a, Postgres>;

mod state;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/death",
            post(death),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/advancement/unlock",
            post(unlock),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/advancement/preview",
            post(preview),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/advancement/complete",
            post(complete),
        )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum DeathState {
    #[default]
    Alive,
    Pending,
    Finalized,
}

impl DeathState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Alive => "alive",
            Self::Pending => "pending",
            Self::Finalized => "finalized",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Advancement {
    id: Uuid,
    from_level: u8,
    to_level: u8,
}

#[derive(Default, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Lifecycle {
    pub(super) death_state: DeathState,
    pub(super) advancement: Option<Advancement>,
}

pub(super) async fn view(tx: &mut Tx<'_>, character: Uuid) -> Result<Lifecycle> {
    let row: Option<(String, Option<Uuid>, Option<i16>)> = sqlx::query_as(
        "SELECT death_state, advancement_id, advancement_from_level
        FROM grimoria.character_sheet_lifecycle WHERE character_id = $1",
    )
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((death_state, id, from_level)) = row else {
        return Ok(Lifecycle::default());
    };
    let death_state = match death_state.as_str() {
        "alive" => DeathState::Alive,
        "pending" => DeathState::Pending,
        "finalized" => DeathState::Finalized,
        _ => return Err(Problem::internal()),
    };
    let advancement = id.zip(from_level).map(|(id, from_level)| Advancement {
        id,
        from_level: from_level as u8,
        to_level: from_level as u8 + 1,
    });
    Ok(Lifecycle {
        death_state,
        advancement,
    })
}

async fn save(tx: &mut Tx<'_>, character: Uuid, lifecycle: &Lifecycle) -> Result<()> {
    sqlx::query(
        "INSERT INTO grimoria.character_sheet_lifecycle
            (character_id, death_state, advancement_id, advancement_from_level)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (character_id) DO UPDATE SET death_state = EXCLUDED.death_state,
            advancement_id = EXCLUDED.advancement_id,
            advancement_from_level = EXCLUDED.advancement_from_level",
    )
    .bind(character)
    .bind(lifecycle.death_state.as_str())
    .bind(lifecycle.advancement.map(|advancement| advancement.id))
    .bind(
        lifecycle
            .advancement
            .map(|advancement| i16::from(advancement.from_level)),
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct LockedSheet {
    account_id: Uuid,
    status: String,
    revision: i32,
    mode: String,
    build: sqlx::types::Json<BuilderInput>,
    state: Value,
}

struct Command<'a> {
    tx: Tx<'a>,
    viewer: Viewer,
    campaign: Uuid,
    character: Uuid,
    sheet: LockedSheet,
    lifecycle: Lifecycle,
}

impl<'a> Command<'a> {
    async fn begin(
        pool: &'a PgPool,
        headers: &HeaderMap,
        campaign: Uuid,
        character: Uuid,
        dm_command: bool,
    ) -> Result<Self> {
        let (mut tx, viewer) = storage::context(pool, headers, campaign).await?;
        if viewer.is_dm != dm_command {
            return Err(Problem::forbidden());
        }
        let sheet = sqlx::query_as(
            "SELECT c.account_id, c.status, s.revision, s.mode, s.build, s.state
            FROM grimoria.characters c JOIN grimoria.character_sheets s
                ON (s.campaign_id, s.character_id) = (c.campaign_id, c.id)
            WHERE c.campaign_id = $1 AND c.id = $2
                AND ($3 OR c.account_id = $4)
            FOR UPDATE OF c, s",
        )
        .bind(campaign)
        .bind(character)
        .bind(viewer.is_dm)
        .bind(viewer.account)
        .fetch_one(&mut *tx)
        .await?;
        let lifecycle = view(&mut tx, character).await?;
        Ok(Self {
            tx,
            viewer,
            campaign,
            character,
            sheet,
            lifecycle,
        })
    }

    fn ensure_active(&self) -> Result<()> {
        if self.sheet.status != "active" {
            return Err(Problem::conflict("La scheda deve essere attiva."));
        }
        Ok(())
    }

    fn ensure_alive(&self) -> Result<()> {
        self.ensure_active()?;
        if self.lifecycle.death_state != DeathState::Alive {
            return Err(Problem::conflict(
                "La morte del personaggio è in attesa di una decisione.",
            ));
        }
        Ok(())
    }

    async fn replay(
        &mut self,
        revision: i32,
        action: &str,
        request_key: Option<&str>,
    ) -> Result<bool> {
        if self.sheet.revision == revision {
            return Ok(false);
        }
        let Some(result_revision) = revision
            .checked_add(1)
            .filter(|rev| *rev <= self.sheet.revision)
        else {
            return Err(stale_revision());
        };
        let recorded: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM grimoria.character_sheet_history
                WHERE campaign_id = $1 AND character_id = $2 AND revision = $3
                    AND actor_id = $4 AND action = $5
                    AND details ->> 'requestKey' IS NOT DISTINCT FROM $6)",
        )
        .bind(self.campaign)
        .bind(self.character)
        .bind(result_revision)
        .bind(self.viewer.account)
        .bind(action)
        .bind(request_key)
        .fetch_one(&mut *self.tx)
        .await?;
        if !recorded {
            return Err(stale_revision());
        }
        Ok(true)
    }

    async fn record(&mut self, action: &str, details: Value, public: bool) -> Result<()> {
        save(&mut self.tx, self.character, &self.lifecycle).await?;
        let revision: i32 = sqlx::query_scalar(
            "UPDATE grimoria.character_sheets SET revision = revision + 1,
                updated_at = clock_timestamp()
            WHERE campaign_id = $1 AND character_id = $2 RETURNING revision",
        )
        .bind(self.campaign)
        .bind(self.character)
        .fetch_one(&mut *self.tx)
        .await?;
        storage::append_history(
            &mut self.tx,
            self.campaign,
            self.character,
            revision,
            self.viewer.account,
            action,
            details,
        )
        .await?;
        audit(
            &mut self.tx,
            self.viewer.account,
            Some(self.campaign),
            action,
            self.character,
        )
        .await?;
        if public {
            invalidate(&mut self.tx, self.campaign).await?;
        } else {
            let recipients: Vec<Uuid> = sqlx::query_scalar(
                "SELECT m.account_id FROM grimoria.memberships m
                JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
                WHERE m.campaign_id = $1 AND m.revoked_at IS NULL
                    AND (m.role = 'dm' OR m.account_id = $2)
                ORDER BY m.account_id",
            )
            .bind(self.campaign)
            .bind(self.sheet.account_id)
            .fetch_all(&mut *self.tx)
            .await?;
            for recipient in recipients {
                invalidate_for(&mut self.tx, self.campaign, recipient).await?;
            }
        }
        Ok(())
    }

    async fn response(mut self) -> Result<Json<Sheet>> {
        let sheet = storage::sheet(
            &mut self.tx,
            self.campaign,
            self.viewer.account,
            self.viewer.is_dm,
            self.character,
        )
        .await?;
        self.tx.commit().await?;
        Ok(Json(sheet))
    }
}

fn stale_revision() -> Problem {
    Problem::conflict("La scheda è stata aggiornata. Riaprila per riprovare.")
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum DeathAction {
    Declare,
    Reverse,
    Finalize,
}

impl DeathAction {
    fn action(&self) -> &'static str {
        match self {
            Self::Declare => "character.death.declare",
            Self::Reverse => "character.death.reverse",
            Self::Finalize => "character.death.finalize",
        }
    }

    fn next_state(&self, current: DeathState) -> Result<DeathState> {
        match (self, current) {
            (Self::Declare, DeathState::Alive | DeathState::Pending) => Ok(DeathState::Pending),
            (Self::Reverse, DeathState::Pending | DeathState::Alive) => Ok(DeathState::Alive),
            (Self::Finalize, DeathState::Pending | DeathState::Finalized) => {
                Ok(DeathState::Finalized)
            }
            (_, DeathState::Finalized) => Err(Problem::conflict("La morte è già definitiva.")),
            (Self::Finalize, DeathState::Alive) => Err(Problem::conflict(
                "Dichiara la morte prima di finalizzarla.",
            )),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeathInput {
    revision: i32,
    action: DeathAction,
}

async fn death(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<DeathInput>,
) -> Result<Json<Sheet>> {
    let mut command = Command::begin(&pool, &headers, campaign, character, true).await?;
    let action = input.action.action();
    if command.replay(input.revision, action, None).await? {
        return command.response().await;
    }
    let previous = command.lifecycle.death_state;
    let next = input.action.next_state(previous)?;
    if next == previous {
        return command.response().await;
    }
    command.ensure_active()?;
    command.lifecycle.death_state = next;
    let finalized = next == DeathState::Finalized;
    let canceled = if finalized {
        sqlx::query(
            "UPDATE grimoria.characters SET status = 'archived' WHERE campaign_id = $1 AND id = $2",
        )
        .bind(campaign)
        .bind(character)
        .execute(&mut *command.tx)
        .await?;
        command.lifecycle.advancement.take()
    } else {
        None
    };
    command
        .record(
            action,
            json!({"from":previous,"to":next,"canceledAdvancement":canceled}),
            finalized,
        )
        .await?;
    command.response().await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnlockInput {
    revision: i32,
}

async fn unlock(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<UnlockInput>,
) -> Result<Json<Sheet>> {
    const ACTION: &str = "character.advancement.unlock";
    let mut command = Command::begin(&pool, &headers, campaign, character, true).await?;
    if command.replay(input.revision, ACTION, None).await? {
        return command.response().await;
    }
    command.ensure_alive()?;
    if command.lifecycle.advancement.is_some() {
        return command.response().await;
    }
    let from_level = sheet_level(&command.sheet.state)?;
    if from_level == 20 {
        return Err(Problem::conflict(
            "Il personaggio ha già raggiunto il livello massimo.",
        ));
    }
    let advancement = Advancement {
        id: Uuid::new_v4(),
        from_level,
        to_level: from_level + 1,
    };
    command.lifecycle.advancement = Some(advancement);
    command
        .record(ACTION, json!({"advancement":advancement}), false)
        .await?;
    command.response().await
}

fn sheet_level(state: &Value) -> Result<u8> {
    state["level"]
        .as_u64()
        .filter(|level| (1..=20).contains(level))
        .map(|level| level as u8)
        .ok_or_else(Problem::internal)
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AdvanceInput {
    revision: i32,
    advancement_id: Uuid,
    build: BuilderInput,
    constitution_modifier: Option<i8>,
}

#[derive(Serialize)]
struct AdvancementPreview {
    evaluation: GuidedEvaluation,
    state: Option<Value>,
    additions: Vec<AppliedGrant>,
    references: Vec<Metadata>,
}

struct AdvancementWork {
    build: BuilderInput,
    preview: AdvancementPreview,
    catalog: ResolvedCatalog,
    replacements: Vec<AppliedReplacement>,
    retired_choices: BTreeMap<String, Vec<String>>,
}

impl Command<'_> {
    fn require_advancement(&self, input: &AdvanceInput) -> Result<Advancement> {
        if input.revision != self.sheet.revision {
            return Err(stale_revision());
        }
        self.ensure_alive()?;
        let level = sheet_level(&self.sheet.state)?;
        self.lifecycle
            .advancement
            .filter(|advancement| {
                advancement.id == input.advancement_id && advancement.from_level == level
            })
            .ok_or_else(|| {
                Problem::conflict("Il Dungeon Master deve sbloccare questo passaggio di livello.")
            })
    }

    async fn review(
        &mut self,
        input: &AdvanceInput,
        advancement: Advancement,
    ) -> Result<AdvancementWork> {
        let previous = &self.sheet.build.0;
        let mut build = input.build.clone();
        let catalog = catalog::with_pins(
            &mut self.tx,
            self.campaign,
            self.sheet.account_id,
            false,
            self.character,
        )
        .await?;
        if previous.explicit_references().any(|reference| catalog.find(reference).is_none()) {
            return Err(Problem::conflict(
                "Il Dungeon Master deve verificare i riferimenti della scheda prima di proseguire.",
            ));
        }
        preserve_build(previous, &mut build, advancement.to_level)?;
        let entries = catalog.entries();
        let policy = policy::sheet_context(&mut self.tx, self.campaign, self.character).await?;
        let past_class_count = usize::from(advancement.from_level);

        // For older transcripts the player can supply missing past class levels, so
        // the engine can compare both levels against the same recorded class plan.
        for reference in &build.classes[previous.classes.len()..past_class_count] {
            if catalog.find_active(reference).is_none() {
                return Err(Problem::bad(
                    "Una classe da trascrivere non è disponibile nel Compendium attivo.",
                ));
            }
        }
        let scores = transcription::transcribed_scores(&self.sheet.state);
        let mut basis = policy.prepare(previous, &catalog);
        basis.classes = build.classes[..past_class_count].to_vec();
        basis.transcribed_scores.clone_from(&scores);
        let before = evaluate_advancement(&entries, &basis, advancement.from_level);
        let mut candidate = policy.prepare(&build, &catalog);
        candidate.transcribed_scores = scores;
        let mut evaluation = evaluate_advancement(&entries, &candidate, advancement.from_level);
        validate_choice_changes(
            previous,
            &before,
            &evaluation,
            &catalog,
            &build,
            advancement.to_level,
        )?;
        let retired_choices = retire_dependent_choices(
            &mut build,
            previous,
            &before,
            &evaluation,
            advancement.to_level,
        );
        if !retired_choices.is_empty() {
            candidate.choices.clone_from(&build.choices);
            evaluation = evaluate_advancement(&entries, &candidate, advancement.from_level);
        }
        let replacements: Vec<_> = evaluation
            .applied_replacements
            .iter()
            .filter(|replacement| replacement.level == advancement.to_level)
            .cloned()
            .collect();
        let operational_additions = evaluation
            .grants
            .iter()
            .filter(|grant| {
                grant.level == advancement.to_level && newly_acquired(grant, &before, &catalog)
            });
        let additions = operational_additions
            .clone()
            .filter(|grant| !replacement_acquisition(grant, &replacements))
            .cloned()
            .collect();
        let references = evaluation
            .references
            .iter()
            .filter_map(|reference| catalog.find(reference).map(|entry| entry.metadata.clone()))
            .collect();
        let state = if evaluation.complete {
            match state::hit_point_change(
                &before,
                &evaluation,
                &build,
                &catalog,
                self.sheet.mode.as_str(),
                input.constitution_modifier,
            ) {
                Ok(change) => Some(state::apply(
                    self.sheet.state.clone(),
                    advancement.to_level,
                    change,
                    &before,
                    &evaluation,
                    &catalog,
                    operational_additions,
                )?),
                Err(issue) => {
                    evaluation.complete = false;
                    evaluation.issues.push(issue);
                    None
                }
            }
        } else {
            None
        };
        Ok(AdvancementWork {
            build,
            preview: AdvancementPreview {
                evaluation: policy.finish(evaluation),
                state,
                additions,
                references,
            },
            catalog,
            replacements,
            retired_choices,
        })
    }
}

async fn preview(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<AdvanceInput>,
) -> Result<Json<AdvancementPreview>> {
    let mut command = Command::begin(&pool, &headers, campaign, character, false).await?;
    let advancement = command.require_advancement(&input)?;
    let mut work = command.review(&input, advancement).await?;
    if let Some(state) = &mut work.preview.state {
        storage::project_state(&mut command.tx, campaign, command.viewer.account, false, character, state).await?;
    }
    command.tx.commit().await?;
    Ok(Json(work.preview))
}

async fn complete(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<AdvanceInput>,
) -> Result<Json<Sheet>> {
    const ACTION: &str = "character.advancement.complete";
    let request = serde_json::to_vec(&input).map_err(|_| Problem::internal())?;
    let request_key = format!("{:x}", Sha256::digest(request));
    let mut command = Command::begin(&pool, &headers, campaign, character, false).await?;
    if command
        .replay(input.revision, ACTION, Some(&request_key))
        .await?
    {
        return command.response().await;
    }
    let advancement = command.require_advancement(&input)?;
    let work = command.review(&input, advancement).await?;
    let state = work.preview.state.ok_or_else(|| {
        Problem::bad(
            "Il passaggio di livello ha ancora scelte o valori non validi. Controlla l’anteprima.",
        )
    })?;
    for reference in &work.preview.evaluation.result.references {
        let entry = work.catalog.find(reference).ok_or_else(Problem::internal)?;
        storage::pin(
            &mut command.tx,
            campaign,
            command.sheet.account_id,
            character,
            entry,
        )
        .await?;
    }
    sqlx::query(
        "UPDATE grimoria.character_sheets SET build = $3, state = $4, evaluation = $5
        WHERE campaign_id = $1 AND character_id = $2",
    )
    .bind(campaign)
    .bind(character)
    .bind(storage::serialize(work.build)?)
    .bind(&state)
    .bind(storage::serialize(work.preview.evaluation)?)
    .execute(&mut *command.tx)
    .await?;
    command.lifecycle.advancement = None;
    command
        .record(
            ACTION,
            json!({
                "requestKey": request_key,
                "advancement": advancement,
                "constitutionModifier": input.constitution_modifier,
                "additions": work.preview.additions,
                "replacements": work.replacements,
                "retiredChoices": work.retired_choices,
            }),
            false,
        )
        .await?;
    command.response().await
}

fn preserve_map<K: Clone + Ord, V: Clone + PartialEq>(
    candidate: &mut BTreeMap<K, V>,
    saved: &BTreeMap<K, V>,
) -> Result<()> {
    for (key, value) in saved {
        let current = candidate.entry(key.clone()).or_insert_with(|| value.clone());
        if current != value {
            return Err(protected_build());
        }
    }
    Ok(())
}

fn preserve_build(previous: &BuilderInput, build: &mut BuilderInput, to_level: u8) -> Result<()> {
    if build.classes.len() != usize::from(to_level) || !build.classes.starts_with(&previous.classes)
    {
        return Err(Problem::bad(
            "Mantieni i livelli di classe registrati e indica la classe di ciascun livello mancante.",
        ));
    }
    if previous.species != build.species
        || previous.background != build.background
        || previous.abilities != build.abilities
        || previous.equipped != build.equipped
        || build
            .hp_rolls
            .keys()
            .any(|key| *key != to_level && !previous.hp_rolls.contains_key(key))
    {
        return Err(protected_build());
    }
    preserve_map(&mut build.choices, &previous.choices)?;
    preserve_map(&mut build.replacements, &previous.replacements)?;
    preserve_map(&mut build.hp_rolls, &previous.hp_rolls)?;
    Ok(())
}

fn protected_build() -> Problem {
    Problem::bad("Le scelte già registrate si possono cambiare solo con una sostituzione prevista.")
}

fn validate_choice_changes(
    previous: &BuilderInput,
    baseline: &BuilderResult,
    result: &BuilderResult,
    catalog: &ResolvedCatalog,
    build: &BuilderInput,
    to_level: u8,
) -> Result<()> {
    let choices = baseline.choices.iter().chain(&result.choices);
    for choice in choices {
        let Some(selected) = build
            .choices
            .get(&choice.id)
            .filter(|_| !previous.choices.contains_key(&choice.id))
        else {
            continue;
        };
        if choice.level != to_level && !selected.is_empty() {
            return Err(Problem::bad(
                "Completa le scelte del nuovo livello. Quelle dei livelli precedenti rimangono invariate.",
            ));
        }
        if choice.options.iter().any(|option| {
            selected.contains(&option.id)
                && option
                    .entry
                    .as_ref()
                    .is_some_and(|entry| catalog.find_active(entry).is_none())
        }) {
            return Err(Problem::bad(
                "Una nuova scelta non è disponibile nel Compendium attivo.",
            ));
        }
    }
    for replacement in baseline.replacements.iter().chain(&result.replacements) {
        if let Some(selected) = build
            .replacements
            .get(&replacement.id)
            .filter(|_| !previous.replacements.contains_key(&replacement.id))
        {
            if replacement.level != to_level {
                return Err(Problem::bad(
                    "Usa solo le sostituzioni previste al nuovo livello.",
                ));
            }
            if replacement.options.iter().any(|option| {
                option.id == selected.new_option
                    && option
                        .entry
                        .as_ref()
                        .is_some_and(|entry| catalog.find_active(entry).is_none())
            }) {
                return Err(Problem::bad(
                    "La nuova opzione della sostituzione non è disponibile nel Compendium attivo.",
                ));
            }
        }
    }
    Ok(())
}

fn retire_dependent_choices(
    build: &mut BuilderInput,
    previous: &BuilderInput,
    baseline: &BuilderResult,
    result: &BuilderResult,
    level: u8,
) -> BTreeMap<String, Vec<String>> {
    let mut retired = BTreeMap::new();
    if !result
        .applied_replacements
        .iter()
        .any(|replacement| replacement.level == level)
    {
        return retired;
    }
    // A selected dependent option can cease to apply when its parent is legally
    // removed. Keep it in immutable history and retain the other valid choices.
    for (id, selections) in &previous.choices {
        let Some(known) = baseline.retained_choices.get(id) else {
            continue;
        };
        let keep = result.retained_choices.get(id);
        let lost: BTreeSet<_> = known
            .iter()
            .filter(|option| keep.is_none_or(|current| !current.contains(option)))
            .collect();
        if lost.is_empty() {
            continue;
        }
        retired.insert(
            id.clone(),
            lost.iter().map(|option| (*option).clone()).collect(),
        );
        let remaining: Vec<_> = selections
            .iter()
            .filter(|option| !lost.contains(option))
            .cloned()
            .collect();
        if remaining.is_empty() {
            build.choices.remove(id);
        } else {
            build.choices.insert(id.clone(), remaining);
        }
    }
    retired
}

fn replacement_acquisition(grant: &AppliedGrant, replacements: &[AppliedReplacement]) -> bool {
    let Benefit::Entry { entry, .. } = &grant.benefit else {
        return false;
    };
    replacements.iter().any(|replacement|
        grant.level == replacement.level && grant.source == replacement.source && entry == &replacement.acquired)
}

fn newly_acquired(
    grant: &AppliedGrant,
    previous: &BuilderResult,
    catalog: &ResolvedCatalog,
) -> bool {
    match &grant.benefit {
        Benefit::Entry { entry, .. } => {
            let stackable = catalog.find(entry).is_some_and(|row| matches!(row.metadata.kind.as_str(),
                "item" | "equipment" | "armor" | "shield" | "weapon" | "magic-item" | "currency")
                || row.engine.data["repeatable"] == true);
            stackable || !previous.grants.iter().any(|earlier|
                matches!(&earlier.benefit, Benefit::Entry { entry: prior, .. } if prior == entry))
        }
        Benefit::Proficiency { entry } => !previous.grants.iter().any(|earlier|
            matches!(&earlier.benefit, Benefit::Proficiency { entry: prior } if prior == entry)),
        _ => true,
    }
}
