use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use grimoria_compendium::builder::{
    AdvancementProficiency, AppliedGrant, AppliedReplacement, Benefit, BuilderInput, BuilderResult,
    ProficiencyRank, TranscribedProficiencies, evaluate_advancement,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use super::super::{
    REST_PROFICIENCY_ADVANCEMENTS,
    catalog::{self, Metadata, ResolvedCatalog},
    language_permission, legacy_printing,
    policy::{self, GuidedEvaluation},
    saved_proficiency_advancements,
    storage::{self, Sheet},
    transcription,
};
use super::{Advancement, Command, sheet_level, stale_revision, state};
use crate::platform::{Problem, Result};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AdvanceInput {
    revision: i32,
    advancement_id: Uuid,
    build: BuilderInput,
    constitution_modifier: Option<i8>,
}

#[derive(Serialize)]
pub(super) struct AdvancementPreview {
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
    active_proficiency_changes: Vec<AdvancementProficiency>,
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

    async fn active_proficiency_changes(&mut self) -> Result<Vec<AdvancementProficiency>> {
        if self.sheet.state["restProficiencyChoices"]
            .as_array()
            .is_none_or(Vec::is_empty)
        {
            return Ok(Vec::new());
        }
        let report: Option<Value> = sqlx::query_scalar(
            "SELECT evaluation FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2",
        )
        .bind(self.campaign)
        .bind(self.character)
        .fetch_one(&mut *self.tx)
        .await?;
        let Some(report) = report else {
            return Ok(Vec::new());
        };
        let pins = storage::sheet_references(
            &mut self.tx,
            self.campaign,
            self.sheet.account_id,
            false,
            self.character,
        )
        .await?;
        Ok(
            crate::platform::game::active_rest_proficiencies(&self.sheet.state, &report, &pins)
                .into_iter()
                .map(|swap| AdvancementProficiency {
                    source: swap.source,
                    choice_id: swap.choice_id,
                    initial: swap.initial,
                    selected: swap.selected,
                })
                .collect(),
        )
    }

    async fn review(
        &mut self,
        input: &AdvanceInput,
        advancement: Advancement,
    ) -> Result<AdvancementWork> {
        crate::platform::catalog::provenance::ensure_safe(&mut self.tx, self.campaign).await?;
        let active_proficiency_changes = self.active_proficiency_changes().await?;
        let previous = &self.sheet.build.0;
        let mut build = input.build.clone();
        let printings = legacy_printing::permitted(
            &mut self.tx,
            self.campaign,
            self.sheet.account_id,
            legacy_printing::Target::Advancement {
                character: self.character,
                window: advancement.id,
            },
        )
        .await?;
        let catalog = if printings.is_empty() {
            catalog::with_pins(
                &mut self.tx,
                self.campaign,
                self.sheet.account_id,
                false,
                self.character,
            )
            .await?
        } else {
            catalog::for_legacy_printings(
                &mut self.tx,
                self.campaign,
                self.sheet.account_id,
                Some(self.character),
                &printings,
            )
            .await?
        };
        if previous
            .explicit_references()
            .any(|reference| catalog.find(reference).is_none())
        {
            return Err(Problem::conflict(
                "Il Dungeon Master deve verificare i riferimenti della scheda prima di proseguire.",
            ));
        }
        preserve_build(previous, &mut build, advancement.to_level)?;
        let entries = catalog.entries();
        let policy = policy::sheet_context(
            &mut self.tx,
            self.campaign,
            self.character,
            self.sheet.origin_rules.as_deref(),
        )
        .await?;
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
        let transcribed_proficiencies = (self.sheet.mode == "transcription").then(|| {
            transcription::transcribed_proficiencies(&self.sheet.state).unwrap_or_default()
        });
        let mut basis = policy.prepare(previous, &catalog);
        basis.legacy_feat_printing_overrides.clear();
        basis.classes = build.classes[..past_class_count].to_vec();
        let mut candidate = policy.prepare(&build, &catalog);
        basis.acquired_language_choices =
            language_permission::acquired(&mut self.tx, self.campaign, self.character, &catalog)
                .await?;
        candidate
            .acquired_language_choices
            .clone_from(&basis.acquired_language_choices);
        for permission in &basis.acquired_language_choices {
            basis
                .historical_references
                .extend([permission.source.clone(), permission.language.clone()]);
        }
        basis
            .confirmed_legacy_asi_choices
            .clone_from(&previous.choices);
        candidate
            .confirmed_legacy_asi_choices
            .clone_from(&previous.choices);
        // A live subclass can depend on a class already pinned by this sheet,
        // even when the active catalog prefers a different edition of that class.
        basis
            .historical_references
            .extend(previous.classes.iter().cloned());
        candidate
            .historical_references
            .extend(previous.classes.iter().cloned());
        let saved_choices: BTreeSet<_> = previous
            .choices
            .values()
            .flatten()
            .map(String::as_str)
            .collect();
        let historical_choices = catalog.historical_sheet_pins().filter(|reference| {
            saved_choices.contains(reference.key().as_str())
                || catalog
                    .find(reference)
                    .is_some_and(|row| row.engine.kind == "feat")
        });
        basis
            .historical_references
            .extend(historical_choices.cloned());
        basis.advancement_proficiencies = saved_proficiency_advancements(&self.sheet.state)?;
        basis.historical_references.extend(
            basis
                .advancement_proficiencies
                .values()
                .flatten()
                .flat_map(|swap| [&swap.source, &swap.initial, &swap.selected])
                .cloned(),
        );
        candidate
            .historical_references
            .extend(basis.historical_references.iter().cloned());
        candidate.historical_references.extend(
            active_proficiency_changes
                .iter()
                .flat_map(|swap| [&swap.source, &swap.initial, &swap.selected])
                .cloned(),
        );
        candidate
            .advancement_proficiencies
            .clone_from(&basis.advancement_proficiencies);
        if !active_proficiency_changes.is_empty() {
            candidate
                .advancement_proficiencies
                .insert(advancement.to_level, active_proficiency_changes.clone());
        }
        if !scores.is_empty() {
            basis.abilities = None;
            candidate.abilities = None;
        }
        basis.transcribed_scores.clone_from(&scores);
        basis
            .transcribed_proficiencies
            .clone_from(&transcribed_proficiencies);
        let before = evaluate_advancement(&entries, &basis, advancement.from_level);
        candidate.transcribed_scores = scores;
        candidate.transcribed_proficiencies = transcribed_proficiencies;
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
        let operational_additions = evaluation.grants.iter().filter(|grant| {
            grant.level == advancement.to_level
                && newly_acquired(
                    grant,
                    &before,
                    &catalog,
                    candidate.transcribed_proficiencies.as_ref(),
                )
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
            active_proficiency_changes,
        })
    }
}

pub(super) async fn preview(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<AdvanceInput>,
) -> Result<Json<AdvancementPreview>> {
    let mut command = Command::begin(&pool, &headers, campaign, character, false).await?;
    let advancement = command.require_advancement(&input)?;
    let mut work = command.review(&input, advancement).await?;
    if let Some(state) = &mut work.preview.state {
        storage::project_state(
            &mut command.tx,
            campaign,
            command.viewer.account,
            false,
            character,
            state,
        )
        .await?;
    }
    command.tx.commit().await?;
    Ok(Json(work.preview))
}

pub(super) async fn complete(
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
    let mut state = work.preview.state.ok_or_else(|| {
        Problem::bad(
            "Il passaggio di livello ha ancora scelte o valori non validi. Controlla l’anteprima.",
        )
    })?;
    if !work.active_proficiency_changes.is_empty() {
        let mut history = saved_proficiency_advancements(&state)?;
        history.insert(advancement.to_level, work.active_proficiency_changes);
        state[REST_PROFICIENCY_ADVANCEMENTS] = storage::serialize(history)?;
    }
    let before_disclosure =
        crate::platform::people::visible_stats(&mut command.tx, campaign, character).await?;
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
    let next_build = storage::serialize(work.build)?;
    let mut report = storage::serialize(work.preview.evaluation)?;
    if super::super::projection::OperationalAccess::needs_paths(&report) {
        let previous: Option<Value> = sqlx::query_scalar(
            "SELECT evaluation FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2",
        )
        .bind(campaign)
        .bind(character)
        .fetch_one(&mut *command.tx)
        .await?;
        if let Some(previous) = previous {
            preserve_historical_grant_paths(&previous, &mut report, advancement.from_level);
        }
    }
    sqlx::query(
        "UPDATE grimoria.character_sheets SET build = $3, state = $4, evaluation = $5
        WHERE campaign_id = $1 AND character_id = $2",
    )
    .bind(campaign)
    .bind(character)
    .bind(&next_build)
    .bind(&state)
    .bind(report)
    .execute(&mut *command.tx)
    .await?;
    crate::platform::game::equipment::seed(
        &mut command.tx,
        campaign,
        character,
        &state,
        &next_build,
    )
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
    crate::platform::people::invalidate_changed_stats(
        &mut command.tx,
        campaign,
        character,
        before_disclosure,
    )
    .await?;
    command.response().await
}

fn preserve_historical_grant_paths(previous: &Value, report: &mut Value, level: u8) {
    let mut legacy = BTreeSet::new();
    for grant in previous["grants"].as_array().into_iter().flatten() {
        if grant["benefit"]["entry"].is_null() {
            continue;
        }
        for origin in
            std::iter::once(grant).chain(grant["alsoGrantedBy"].as_array().into_iter().flatten())
        {
            if origin["grantPath"].is_null() {
                legacy.insert((
                    origin["source"].to_string(),
                    grant["benefit"]["entry"].to_string(),
                    grant["benefit"]["kind"].as_str().unwrap_or_default(),
                    origin["level"].as_u64(),
                ));
            }
        }
    }
    if let Some(grants) = report.get_mut("grants").and_then(Value::as_array_mut) {
        for grant in grants {
            let target = grant["benefit"]["entry"].to_string();
            let kind = grant["benefit"]["kind"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            let retain = |origin: &mut Value| {
                if origin["grantPath"].is_string()
                    && legacy.contains(&(
                        origin["source"].to_string(),
                        target.clone(),
                        kind.as_str(),
                        origin["level"].as_u64(),
                    ))
                    && let Some(origin) = origin.as_object_mut()
                {
                    origin.remove("grantPath");
                }
            };
            retain(grant);
            for origin in grant
                .get_mut("alsoGrantedBy")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                retain(origin);
            }
        }
    }
    for field in ["alwaysPreparedSpells", "grantedSpells"] {
        if let Some(spells) = report.get_mut(field).and_then(Value::as_array_mut) {
            for spell in spells {
                if spell["grantPath"].is_string()
                    && spell["grantLevel"]
                        .as_u64()
                        .is_some_and(|acquired| acquired <= u64::from(level))
                    && legacy.contains(&(
                        spell["source"].to_string(),
                        spell["entry"].to_string(),
                        "entry",
                        spell["grantLevel"].as_u64(),
                    ))
                    && let Some(spell) = spell.as_object_mut()
                {
                    spell.remove("grantPath");
                    spell.remove("grantLevel");
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn replay_keeps_pathless_historical_provenance_and_records_a_new_exact_grant() {
    let source = json!({"entryId":"class.example.guide","packId":"example.pack","packVersion":"1.0.0","revision":1});
    let target = json!({"entryId":"spell.example.reserved","packId":"example.pack","packVersion":"1.0.0","revision":1});
    let old = json!({"source":source,"level":1,"benefit":{"kind":"entry","entry":target}});
    let mut report = json!({"grants":[{"source":source,"level":1,"grantPath":"old","benefit":old["benefit"],
        "alsoGrantedBy":[{"source":source,"level":2,"grantPath":"new"}]}],
        "alwaysPreparedSpells":[{"source":source,"entry":target,"grantPath":"old","grantLevel":1},
                                {"source":source,"entry":target,"grantPath":"new","grantLevel":2}]});
    preserve_historical_grant_paths(&json!({"grants":[old]}), &mut report, 1);
    assert!(report["grants"][0].get("grantPath").is_none());
    assert_eq!(report["grants"][0]["alsoGrantedBy"][0]["grantPath"], "new");
    assert!(report["alwaysPreparedSpells"][0].get("grantPath").is_none());
    assert_eq!(report["alwaysPreparedSpells"][1]["grantPath"], "new");
}

fn preserve_map<K: Clone + Ord, V: Clone + PartialEq>(
    candidate: &mut BTreeMap<K, V>,
    saved: &BTreeMap<K, V>,
) -> Result<()> {
    for (key, value) in saved {
        let current = candidate
            .entry(key.clone())
            .or_insert_with(|| value.clone());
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
    let mut identities = BTreeMap::new();
    for class in &build.classes {
        let reference = identities.entry(&class.entry_id).or_insert(class);
        if *reference != class {
            return Err(Problem::bad(
                "Prosegui con la revisione della classe già registrata.",
            ));
        }
    }
    if previous.species != build.species
        || previous.background != build.background
        || previous.abilities != build.abilities
        || build.origin_ability_allocation.is_some()
        || !build.origin_ability_tokens.is_empty()
        || previous.equipped != build.equipped
        || previous.purchases != build.purchases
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
    build.profile.clone_from(&previous.profile);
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
                && option.entry.as_ref().is_some_and(|entry| {
                    catalog.find_active(entry).is_none()
                        && !(option.authorized_printing
                            && option.available
                            && catalog.legacy_printing_overrides.contains(entry))
                })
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
    replacements.iter().any(|replacement| {
        grant.level == replacement.level
            && grant.source == replacement.source
            && entry == &replacement.acquired
    })
}

fn newly_acquired(
    grant: &AppliedGrant,
    previous: &BuilderResult,
    catalog: &ResolvedCatalog,
    transcription: Option<&TranscribedProficiencies>,
) -> bool {
    match &grant.benefit {
        Benefit::Entry { entry, .. } => {
            let stackable = catalog.find(entry).is_some_and(|row| matches!(row.metadata.kind.as_str(),
                "item" | "equipment" | "armor" | "shield" | "weapon" | "magic-item" | "currency")
                || row.engine.data["repeatable"] == true);
            stackable || !previous.grants.iter().any(|earlier|
                matches!(&earlier.benefit, Benefit::Entry { entry: prior, .. } if prior == entry))
        }
        Benefit::Proficiency { entry } => !previous.grants.iter().any(|earlier| {
            let replaced_by_transcription = transcription.is_some_and(|snapshot| {
                earlier.level <= snapshot.level
                    && snapshot.skill_rank(entry).is_some_and(|rank| rank < ProficiencyRank::Proficient)
            });
            !replaced_by_transcription
                && matches!(&earlier.benefit, Benefit::Proficiency { entry: prior } if prior == entry)
        }),
        _ => true,
    }
}
