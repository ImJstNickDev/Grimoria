use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use grimoria_compendium::builder::EntryRef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json as DbJson};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    CommandMeta, GameActor, GameEvent, LockedSheet, RuntimeAction, Tx, begin_mechanics,
    changed_for_character, complete, lock_sheets, policy, read_private, record_event,
    require_enrollment, reserve, resource_conversions,
    resources::{self, ConversionId, ConversionTurn, WILD_RESURGENCE, active_capability},
    rest_rules::{
        self, Choice, Outcome, Resolution, RestEdition, RestKind, rest_song, slot_recovery,
    },
    save,
};
use crate::platform::{
    Problem, Result,
    builder::storage::{SheetReference, sheet_references},
    combat::{AbilityCombat, OwnTurn},
    game::{
        effects::{exhaustion, rest_reduction},
        live_session, require_session,
    },
    options::require_module_tx,
};

mod storage;

use storage::{
    Changes, PendingChoice, Progress, candidates, configured_ruleset, participant_enrollment,
    pending_choices, progress,
};
pub(super) use storage::{has_recorded_long_rest, pending_resource_choice};

const DECLARED: &str = "rest.declared";
const CHOICE_RESOLVED: &str = "rest.choice_resolved";
const CHOICE_SKIPPED: &str = "rest.choice_skipped";

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/rests",
            get(roster).post(declare),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/rests",
            get(character_view),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/rests/{rest}/choices",
            post(resolve),
        )
}

#[derive(Serialize)]
struct ByKind<T> {
    short: T,
    long: T,
}

impl<T> ByKind<T> {
    fn new(map: impl Fn(RestKind) -> T) -> Self {
        Self {
            short: map(RestKind::Short),
            long: map(RestKind::Long),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Requirement {
    code: &'static str,
    message: String,
    can_override: bool,
}

impl Requirement {
    fn unavailable() -> Self {
        Self {
            code: "rest_unavailable",
            message: "Il personaggio non può partecipare al riposo.".into(),
            can_override: false,
        }
    }

    fn from_problem(problem: Problem, can_override: bool) -> Self {
        Self {
            code: problem.code,
            message: problem.message,
            can_override,
        }
    }
}

fn unconfirmed_requirements() -> Problem {
    conflict(
        "rest_requirements_unconfirmed",
        "Conferma i requisiti verificati al tavolo oppure registra una deroga motivata.",
    )
}

fn pending_requirement() -> Problem {
    conflict(
        "rest_choices_pending",
        "Completa o salta le scelte del riposo precedente prima di iniziarne un altro.",
    )
}

fn conflict(code: &'static str, message: &str) -> Problem {
    Problem::new(StatusCode::CONFLICT, code, message)
}

fn requirements(
    kind: RestKind,
    edition: RestEdition,
    sheet: &LockedSheet,
    playable: bool,
    has_pending: bool,
) -> Vec<Requirement> {
    if !playable {
        return vec![Requirement::unavailable()];
    }
    let mut list = Vec::new();
    if has_pending {
        list.push(Requirement::from_problem(pending_requirement(), false));
    }
    if let Err(problem) = rest_rules::requirements(kind, edition, sheet) {
        let can_override = problem.code == "rest_minimum_hp";
        list.push(Requirement::from_problem(problem, can_override));
    }
    list
}

fn attestations(edition: RestEdition) -> ByKind<Vec<&'static str>> {
    ByKind::new(|kind| match (edition, kind) {
        (RestEdition::Legacy, RestKind::Short) => {
            vec!["È trascorsa almeno un’ora di riposo con sole attività leggere."]
        }
        (RestEdition::Legacy, RestKind::Long) => vec![
            "Sono trascorse almeno otto ore, con almeno sei ore di sonno e al massimo due di attività leggere, salvo capacità pertinenti.",
            "Il riposo non è stato interrotto da almeno un’ora di attività faticosa.",
            "Questo è il primo riposo lungo del personaggio nell’intervallo di ventiquattro ore.",
        ],
        (_, RestKind::Short) => vec![
            "È trascorsa almeno un’ora di riposo con sole attività leggere, senza interruzioni che richiedano di ricominciare.",
        ],
        (_, RestKind::Long) => vec![
            "Sono trascorse almeno otto ore, con almeno sei ore di sonno e al massimo due di attività leggere, salvo capacità pertinenti.",
            "Le interruzioni sono state risolte e il riposo è stato prolungato quanto richiesto.",
            "Prima di iniziare sono trascorse almeno sedici ore dalla fine del precedente riposo lungo.",
        ],
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Participant {
    character_id: Uuid,
    name: String,
    revision: i32,
    edition: RestEdition,
    needs_exhaustion_recovery_confirmation: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    exhaustion_recovery_blocked: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    daily_slot_recovery_used: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    rest_song_die: Option<u8>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    rest_song_beneficiary: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reduction_confirmations: Vec<rest_reduction::OutsideConfirmation>,
    short: Vec<Requirement>,
    long: Vec<Requirement>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Roster {
    membership_epoch: Uuid,
    session_id: Option<Uuid>,
    participants: Vec<Participant>,
    attestations: ByKind<Vec<&'static str>>,
}

async fn roster(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Roster>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    let session_id = live_session(&mut tx, campaign).await?;
    let configured = configured_ruleset(&mut tx, campaign).await?;
    let mut summary_edition = None;
    let mut mixed = false;
    let mut participants = Vec::new();
    for candidate in candidates(&mut tx, campaign, None).await? {
        let sheet = &candidate.sheet;
        let edition = rest_rules::edition_for_sheet(configured.as_deref(), sheet);
        if let Some(first) = summary_edition {
            mixed |= first != edition;
        } else {
            summary_edition = Some(edition);
        }
        let playable = sheet.playable(&mut tx).await?.playable();
        let has_pending = progress(
            &mut tx,
            campaign,
            sheet.character_id,
            Some(candidate.owner_joined_at),
            None,
        )
        .await?
        .iter()
        .any(Progress::blocks_next_rest);
        let checks = ByKind::new(|kind| requirements(kind, edition, sheet, playable, has_pending));
        let (needs_exhaustion_recovery_confirmation, exhaustion_recovery_blocked) =
            exhaustion::rest_attestations(&sheet.state)?;
        let daily_slot_recovery_used = read_private(&mut tx, sheet.character_id)
            .await?
            .slot_recovery_uses
            .daily_used();
        let (rest_song_die, rest_song_beneficiary) =
            if playable && exhaustion::hit_points(&sheet.state).is_ok() {
                let references = owner_references(&mut tx, campaign, sheet).await?;
                let die = rest_song::performer_die(&mut tx, sheet, &references).await?;
                let pools = resources::visible_pools(&sheet.state, &sheet.report, &references);
                let can_benefit =
                    rest_rules::short_hit_dice_choice(sheet, &references, &pools)?.is_some();
                (die, can_benefit)
            } else {
                (None, false)
            };
        participants.push(Participant {
            character_id: sheet.character_id,
            name: candidate.name,
            revision: sheet.revision,
            edition,
            needs_exhaustion_recovery_confirmation,
            exhaustion_recovery_blocked,
            daily_slot_recovery_used,
            rest_song_die,
            rest_song_beneficiary,
            reduction_confirmations: rest_reduction::outside_confirmations(&sheet.state)?,
            short: checks.short,
            long: checks.long,
        });
    }
    participants.sort_unstable_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then(a.character_id.cmp(&b.character_id))
    });
    let attestations = if mixed {
        ByKind::new(|kind| match kind {
            RestKind::Short => vec![
                "Durata, attività e interruzioni sono conformi alle regole dei personaggi selezionati.",
            ],
            RestKind::Long => vec![
                "Durata, attività, interruzioni e intervallo dal riposo lungo precedente sono conformi alle regole dei personaggi selezionati.",
            ],
        })
    } else {
        attestations(summary_edition.unwrap_or_else(|| RestEdition::parse(configured.as_deref())))
    };
    tx.commit().await?;
    Ok(Json(Roster {
        membership_epoch: actor.membership_epoch,
        session_id,
        participants,
        attestations,
    }))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeclareInput {
    protocol_version: u32,
    command_id: Uuid,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    kind: RestKind,
    requirements_confirmed: bool,
    participants: Vec<ParticipantInput>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ParticipantInput {
    character_id: Uuid,
    expected_revision: i32,
    override_reason: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    exhaustion_recovery_confirmed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    new_game_day: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rest_song_performer_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    confirmed_reductions: BTreeSet<Uuid>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeclareOutput {
    rest_id: Uuid,
    participants: Vec<ParticipantOutput>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ParticipantOutput {
    character_id: Uuid,
    revision: i32,
    pending_choices: usize,
}

async fn declare(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    input: std::result::Result<Json<DeclareInput>, JsonRejection>,
) -> Result<Json<Value>> {
    let Json(input) = input.map_err(|_| Problem::bad("Controlla i dati del riposo."))?;
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    require_enrollment(&actor, input.expected_membership_epoch)?;

    let selected: BTreeMap<_, _> = input
        .participants
        .iter()
        .map(|row| (row.character_id, row))
        .collect();
    if selected.is_empty() || selected.len() != input.participants.len() {
        return Err(Problem::bad("Seleziona uno o più personaggi distinti."));
    }
    if !input.requirements_confirmed && selected.values().any(|row| row.override_reason.is_none()) {
        return Err(unconfirmed_requirements());
    }
    let performers: BTreeSet<_> = selected
        .values()
        .filter_map(|row| row.rest_song_performer_id)
        .collect();
    if !performers.is_empty()
        && (input.kind != RestKind::Short
            || performers
                .iter()
                .any(|performer| !selected.contains_key(performer)))
    {
        return Err(Problem::bad(
            "Scegli un esecutore che partecipi allo stesso riposo breve.",
        ));
    }
    let ids = selected.keys().copied().collect::<Vec<_>>();
    // Lock all the affected sheets before reserving the command or touching the
    // outbox. Participants of concurrent declarations share the same lock order
    // as the other game commands with multiple targets.
    super::super::inventory::lock_campaign(&mut tx, campaign, true).await?;
    let mut candidates = candidates(&mut tx, campaign, Some(&ids)).await?;
    if candidates.len() != ids.len() {
        return Err(Problem::missing());
    }
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(result) = reserve(&mut tx, campaign, &actor, &meta, DECLARED, &input).await? {
        tx.commit().await?;
        return Ok(Json(result));
    }
    let session_id = require_session(&mut tx, campaign, input.expected_session_id).await?;
    let mut rest_song_dice = BTreeMap::new();
    for candidate in candidates
        .iter()
        .filter(|row| performers.contains(&row.sheet.character_id))
    {
        let sheet = &candidate.sheet;
        let references = owner_references(&mut tx, campaign, sheet).await?;
        let faces = rest_song::performer_die(&mut tx, sheet, &references)
            .await?
            .ok_or_else(|| {
                Problem::conflict(
                    "L’esecutore scelto non dispone di un canto di riposo applicabile.",
                )
            })?;
        rest_song_dice.insert(sheet.character_id, faces);
    }
    let configured = configured_ruleset(&mut tx, campaign).await?;
    let rest_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.character_rests
            (id, campaign_id, session_id, kind, requirements_confirmed, declared_by, command_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(rest_id)
    .bind(campaign)
    .bind(session_id)
    .bind(kind_name(input.kind))
    .bind(input.requirements_confirmed)
    .bind(actor.account_id)
    .bind(meta.command_id)
    .execute(&mut *tx)
    .await?;

    let mut participants = Vec::new();
    for candidate in &mut candidates {
        let sheet = &mut candidate.sheet;
        let selection = selected[&sheet.character_id];
        require_revision(sheet.revision, selection.expected_revision)?;
        if super::super::transformation::object::is_effective(&sheet.state)
            || !sheet.playable(&mut tx).await?.playable()
        {
            return Err(conflict(
                "rest_unavailable",
                "Il personaggio non può partecipare al riposo.",
            ));
        }
        let edition = rest_rules::edition_for_sheet(configured.as_deref(), sheet);
        let override_reason = validate_override(
            input.kind,
            edition,
            sheet,
            selection.override_reason.as_deref(),
            input.requirements_confirmed,
        )?;
        let mut expired_choices = Vec::new();
        for mut previous in progress(&mut tx, campaign, sheet.character_id, None, None).await? {
            if previous.owner_joined_at == candidate.owner_joined_at && previous.blocks_next_rest()
            {
                return Err(pending_requirement());
            }
            let expired = previous.expire(
                input.kind,
                input.requirements_confirmed,
                candidate.owner_joined_at,
            );
            if !expired.is_empty() {
                previous.save(&mut tx, campaign, sheet.character_id).await?;
                expired_choices.extend(expired);
            }
        }

        // Calculate only from the participant's visible pinned references.
        // Another reader or a catalog grant specific to the Dungeon Master
        // cannot change the effects or reveal a private source to the player.
        let references = owner_references(&mut tx, campaign, sheet).await?;
        let mut private = read_private(&mut tx, sheet.character_id).await?;
        if selection.new_game_day {
            private.slot_recovery_uses.new_game_day();
        }
        let original_items = sheet.state.get("items").cloned();
        let legacy =
            super::equipment::legacy_pool_state(&mut tx, sheet.character_id, &sheet.state).await?;
        if let Some(legacy_items) = legacy.get("items") {
            sheet.state["items"] = legacy_items.clone();
        }
        let declared = resource_conversions::qualified(&mut tx, sheet, &references).await?;
        let mut outcome = rest_rules::begin_attested(
            input.kind,
            edition,
            sheet,
            &mut private,
            &references,
            &declared,
            selection.exhaustion_recovery_confirmed,
            &selection.confirmed_reductions,
        )?;
        let song_faces = selection
            .rest_song_performer_id
            .map(|performer| rest_song_dice[&performer]);
        if let Some(faces) = song_faces {
            rest_song::attach(&mut outcome, faces)?;
        }
        if let Some(items) = original_items {
            sheet.state["items"] = items;
        }
        let owner = super::super::enroll(&mut tx, campaign, sheet.account_id, false).await?;
        let (before, after) = super::equipment::recharge_at_rest(
            &mut tx,
            campaign,
            &owner,
            sheet.character_id,
            input.kind,
        )
        .await?;
        append_charge_changes(&mut outcome, before, after)?;
        rest_rules::prepare_choices(
            &mut tx,
            campaign,
            input.kind,
            sheet,
            &references,
            &mut outcome,
        )
        .await?;
        if !input.requirements_confirmed {
            outcome
                .pending
                .retain(|choice| !matches!(choice, Choice::ReplaceRestProficiency { .. }));
        }
        if !outcome
            .pending
            .iter()
            .any(|choice| choice.conversion_options().is_some())
        {
            outcome.pending.extend(
                slot_recovery::plans(&mut tx, input.kind, sheet, &references, &private)
                    .await?
                    .into_iter()
                    .map(|plan| Choice::RecoverSpellSlots { plan }),
            );
        }
        let changes = Changes::from_outcome(&outcome);
        let revision = save_outcome(&mut tx, campaign, sheet, &private, &outcome).await?;
        let pending_choices = pending_choices(outcome.pending);
        sqlx::query(
            "INSERT INTO grimoria.character_rest_progress
                (campaign_id, rest_id, character_id, owner_joined_at,
                 edition, override_reason, pending_choices, changes)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(campaign)
        .bind(rest_id)
        .bind(sheet.character_id)
        .bind(candidate.owner_joined_at)
        .bind(DbJson(edition))
        .bind(&override_reason)
        .bind(DbJson(&pending_choices))
        .bind(DbJson(&changes))
        .execute(&mut *tx)
        .await?;
        record_event(
            &mut tx,
            campaign,
            &actor,
            GameEvent {
                kind: DECLARED,
                session_id,
                character_id: Some(sheet.character_id),
                command_id: Some(meta.command_id),
                before: changes.before,
                after: rest_event_after(
                    changes.after,
                    json!({
                        "restId":rest_id, "restKind":input.kind, "edition":edition,
                        "requirementsConfirmed":input.requirements_confirmed, "overrideReason":override_reason,
                        "exhaustionRecoveryConfirmed":selection.exhaustion_recovery_confirmed,
                        "newGameDay":selection.new_game_day,
                        "restSongDie":song_faces,
                        "pendingChoices":pending_choices.len(), "expiredChoices":expired_choices,
                    }),
                )?,
                disclosure: None,
            },
        )
        .await?;
        participants.push(ParticipantOutput {
            character_id: sheet.character_id,
            revision,
            pending_choices: pending_choices.len(),
        });
    }

    let result = serde_json::to_value(DeclareOutput {
        rest_id,
        participants,
    })
    .map_err(|_| Problem::internal())?;
    complete(&mut tx, campaign, &actor, &meta, &result).await?;
    for candidate in &candidates {
        changed_for_character(
            &mut tx,
            campaign,
            candidate.sheet.account_id,
            "character.sheet_changed",
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(result))
}

fn append_charge_changes(
    outcome: &mut Outcome,
    before: Vec<Value>,
    after: Vec<Value>,
) -> Result<()> {
    if before.is_empty() {
        return Ok(());
    }
    for (delta, values) in [(&mut outcome.before, before), (&mut outcome.after, after)] {
        delta["resources"]
            .as_array_mut()
            .ok_or_else(Problem::internal)?
            .extend(values);
    }
    Ok(())
}

fn kind_name(kind: RestKind) -> &'static str {
    match kind {
        RestKind::Short => "short",
        RestKind::Long => "long",
    }
}

fn read_kind(kind: &str) -> Result<RestKind> {
    match kind {
        "short" => Ok(RestKind::Short),
        "long" => Ok(RestKind::Long),
        _ => Err(Problem::internal()),
    }
}

fn validate_override(
    kind: RestKind,
    edition: RestEdition,
    sheet: &LockedSheet,
    reason: Option<&str>,
    attested: bool,
) -> Result<Option<String>> {
    let requirement = rest_rules::requirements(kind, edition, sheet);
    let needs_override = requirement.is_err() || !attested;
    if let Err(problem) = requirement
        && (reason.is_none() || problem.code != "rest_minimum_hp")
    {
        return Err(problem);
    }
    match (needs_override, reason.map(str::trim)) {
        (false, None) => Ok(None),
        (false, Some(_)) => Err(Problem::bad(
            "Il personaggio soddisfa già i requisiti del riposo.",
        )),
        (true, None) => Err(unconfirmed_requirements()),
        (true, Some(reason))
            if !reason.contains('\0') && (1..=500).contains(&reason.chars().count()) =>
        {
            Ok(Some(reason.to_owned()))
        }
        (true, Some(_)) => Err(Problem::bad(
            "Indica una motivazione da 1 a 500 caratteri per la deroga.",
        )),
    }
}

fn require_revision(revision: i32, expected: i32) -> Result<()> {
    if revision != expected {
        return Err(conflict(
            "revision_conflict",
            "La scheda è cambiata. Aggiorna i dati prima di riprovare.",
        ));
    }
    Ok(())
}

async fn owner_references(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &LockedSheet,
) -> Result<Vec<SheetReference>> {
    sheet_references(tx, campaign, sheet.account_id, false, sheet.character_id).await
}

async fn save_outcome(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    sheet: &LockedSheet,
    private: &super::PrivateState,
    outcome: &Outcome,
) -> Result<i32> {
    if outcome.revived() {
        sqlx::query(
            "UPDATE grimoria.character_sheet_lifecycle
             SET stable = false, death_save_successes = 0, death_save_failures = 0
             WHERE character_id = $1 AND death_state = 'alive'",
        )
        .bind(sheet.character_id)
        .execute(&mut **tx)
        .await?;
    }
    save(
        tx,
        campaign,
        sheet.character_id,
        Some(&sheet.state),
        Some(private),
    )
    .await
}

fn rest_event_after(delta: Value, rest_metadata: Value) -> Result<Value> {
    let mut after = delta.as_object().cloned().ok_or_else(Problem::internal)?;
    after.extend(
        rest_metadata
            .as_object()
            .ok_or_else(Problem::internal)?
            .clone(),
    );
    Ok(Value::Object(after))
}

#[derive(Default)]
pub(in crate::platform::game) struct RestHistoryVisibility {
    resources: BTreeSet<Uuid>,
    portent: bool,
    conversion: bool,
    visible_references: BTreeSet<EntryRef>,
}

impl RestHistoryVisibility {
    fn new(sheet: &LockedSheet, references: &[SheetReference]) -> Self {
        Self {
            resources: resources::visible_pools(&sheet.state, &sheet.report, references)
                .iter()
                .map(|pool| pool.id)
                .collect(),
            portent: rest_rules::portent_count(sheet, references).is_some(),
            conversion: active_capability(&sheet.report, references, WILD_RESURGENCE).is_some(),
            visible_references: references.iter().map(resources::entry_reference).collect(),
        }
    }

    pub(in crate::platform::game) fn filter(&self, delta: &mut Value) {
        let owns_resource = |item: &Value| {
            item["resourceId"]
                .as_str()
                .and_then(|id| Uuid::parse_str(id).ok())
                .is_some_and(|id| self.resources.contains(&id))
        };
        if let Some(resources) = delta.get_mut("resources").and_then(Value::as_array_mut) {
            resources.retain(owns_resource);
        }
        let Some(delta) = delta.as_object_mut() else {
            return;
        };
        if let Some(choices) = delta.get_mut("restChoices").and_then(Value::as_array_mut) {
            choices.retain(|row| {
                resources::read_reference(&row["source"])
                    .is_some_and(|reference| self.visible_references.contains(&reference))
                    && (row["option"].is_null()
                        || resources::read_reference(&row["option"])
                            .is_some_and(|reference| self.visible_references.contains(&reference)))
            });
        }
        if let Some(reductions) = delta
            .get_mut("restReductions")
            .and_then(Value::as_array_mut)
        {
            reductions.retain(|row| {
                resources::read_reference(&row["source"])
                    .is_some_and(|reference| self.visible_references.contains(&reference))
            });
        }
        if let Some(uses) = delta
            .get_mut("usedResourceRecoveries")
            .and_then(Value::as_array_mut)
        {
            uses.retain(|row| {
                resources::read_reference(row)
                    .is_some_and(|reference| self.visible_references.contains(&reference))
            });
        }
        if !self.portent {
            delta.remove("portent");
        }
        if !self.conversion {
            delta.remove("wildShapeToSlotUsed");
        }
        let displayed_balance = delta
            .get("resources")
            .and_then(Value::as_array)
            .is_some_and(|resources| !resources.is_empty());
        let Some(resolution) = delta.get_mut("resolution").and_then(Value::as_object_mut) else {
            return;
        };
        match resolution.get("kind").and_then(Value::as_str) {
            Some("recordPortent") if !self.portent => {
                resolution.remove("results");
            }
            Some("convertWildShape")
                if !self.conversion
                    || !owns_resource(&json!({"resourceId":resolution.get("fromResourceId")})) =>
            {
                resolution.remove("conversionId");
                resolution.remove("fromResourceId");
                resolution.remove("confirmTurn");
            }
            Some("recoverSorceryPoints") if !displayed_balance => {
                resolution.remove("amount");
            }
            Some("spendHitDice" | "recoverHitDice" | "recoverSpellSlots") => {
                for key in ["rolls", "allocations"] {
                    if let Some(rows) = resolution.get_mut(key).and_then(Value::as_array_mut) {
                        rows.retain(owns_resource);
                    }
                }
                if resolution.contains_key("source")
                    && !resolution
                        .get("source")
                        .and_then(resources::read_reference)
                        .is_some_and(|reference| self.visible_references.contains(&reference))
                {
                    resolution.remove("source");
                    resolution.remove("allocations");
                    resolution.remove("confirmed");
                }
            }
            _ => {}
        }
    }
}

pub(in crate::platform::game) async fn rest_history_visibility(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    character: Uuid,
) -> Result<Option<RestHistoryVisibility>> {
    match lock_sheets(tx, campaign, character, actor, None, false).await {
        Ok((sheet, _)) => {
            let references = owner_references(tx, campaign, &sheet).await?;
            let mut visibility = RestHistoryVisibility::new(&sheet, &references);
            visibility.resources.extend(
                super::equipment::inventory_pools(tx, campaign, actor, character)
                    .await?
                    .iter()
                    .map(|pool| pool.id),
            );
            Ok(Some(visibility))
        }
        Err(problem) if problem.status == StatusCode::NOT_FOUND => Ok(None),
        Err(problem) => Err(problem),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CharacterView {
    membership_epoch: Uuid,
    session_id: Option<Uuid>,
    revision: i32,
    short: Preview,
    long: Preview,
    requirements: ByKind<Vec<Requirement>>,
    attestations: ByKind<Vec<&'static str>>,
    pending: Vec<RestView>,
}

#[derive(Serialize)]
struct Preview {
    changes: Changes,
    choices: Vec<Choice>,
}

impl From<Outcome> for Preview {
    fn from(outcome: Outcome) -> Self {
        Self {
            changes: Changes::from_outcome(&outcome),
            choices: outcome.pending,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RestView {
    rest_id: Uuid,
    kind: RestKind,
    #[serde(with = "time::serde::rfc3339")]
    declared_at: OffsetDateTime,
    requirements_confirmed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    override_reason: Option<String>,
    changes: DbJson<Changes>,
    choices: Vec<ChoiceView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChoiceView {
    id: Uuid,
    choice: Option<Choice>,
    can_resolve: bool,
    can_skip: bool,
}

async fn character_view(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<CharacterView>> {
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    let (mut sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, false).await?;
    sheet.state = super::equipment::legacy_pool_state(&mut tx, character, &sheet.state).await?;
    let access = sheet.playable(&mut tx).await?;
    let effective = policy::effective(&mut tx, campaign, &actor, &access).await?;
    let references = owner_references(&mut tx, campaign, &sheet).await?;
    let private = read_private(&mut tx, character).await?;
    let configured = configured_ruleset(&mut tx, campaign).await?;
    let edition = rest_rules::edition_for_sheet(configured.as_deref(), &sheet);
    let active_participant =
        actor.account_id == sheet.account_id && access.playable() && !actor.is_dm;
    let active_enrollment = if active_participant {
        Some(actor.joined_at)
    } else if actor.is_dm && access.active {
        participant_enrollment(&mut tx, campaign, sheet.account_id).await?
    } else {
        None
    };
    let rows = if let Some(enrollment) = active_enrollment {
        progress(&mut tx, campaign, character, Some(enrollment), None).await?
    } else {
        Vec::new()
    };
    let has_pending = rows.iter().any(Progress::blocks_next_rest);
    let declared = resource_conversions::qualified(&mut tx, &sheet, &references).await?;
    let own_turn = if active_participant
        && rows.iter().any(|row| {
            row.pending_choices.iter().any(|pending| {
                pending
                    .choice
                    .conversion_options()
                    .is_some_and(|conversions| {
                        conversions.iter().any(|option| {
                            option.id == ConversionId::SlotToWildShape
                                || option.id == ConversionId::Declared && declared.reads_turns()
                        })
                    })
            })
        }) {
        AbilityCombat::read_own_turn(&mut tx, campaign, character, &actor, false).await?
    } else {
        OwnTurn::Physical
    };
    let slot_turn = ConversionTurn::new(own_turn, private.slot_to_wild_shape_visit);
    let pools = resources::visible_pools(&sheet.state, &sheet.report, &references);
    let mut visibility = RestHistoryVisibility::new(&sheet, &references);
    let charges = super::equipment::inventory_pools(&mut tx, campaign, &actor, character).await?;
    visibility
        .resources
        .extend(charges.iter().map(|pool| pool.id));
    let mut pending = Vec::new();
    let slot_plans =
        slot_recovery::plans(&mut tx, RestKind::Short, &sheet, &references, &private).await?;
    for mut row in rows {
        if !actor.is_dm {
            visibility.filter(&mut row.changes.before);
            visibility.filter(&mut row.changes.after);
        }
        let kind = read_kind(&row.kind)?;
        let mut choices = Vec::new();
        for PendingChoice { id, mut choice } in row.pending_choices.0 {
            let acquired = match choice {
                Choice::RecordPortent { .. } => visibility.portent,
                Choice::RecordD20Substitution {
                    ref source, count, ..
                } => {
                    super::d20_substitution::can_record(&mut tx, &sheet, &references, source, count)
                        .await?
                }
                Choice::ConvertWildShape { .. } => visibility.conversion,
                Choice::GrantResourceful { .. } => {
                    active_capability(&sheet.report, &references, resources::RESOURCEFUL).is_some()
                }
                _ => true,
            };
            let visible = (row.requirements_confirmed
                || !matches!(choice, Choice::ReplaceRestProficiency { .. }))
                && acquired
                && choice.retain_resources(&visibility.resources)
                && choice.retain_visible(&references)
                && slot_recovery::refresh(&mut choice, &slot_plans)
                && rest_rules::refresh_preparation_choice(
                    &mut tx,
                    campaign,
                    kind,
                    &sheet,
                    &references,
                    &mut choice,
                )
                .await?
                && rest_rules::rest_choice::refresh(
                    &mut tx,
                    campaign,
                    kind,
                    &sheet,
                    &references,
                    &mut choice,
                )
                .await?;
            if visible || active_participant {
                if active_participant
                    && let Choice::ConvertWildShape { conversions, .. }
                    | Choice::ConvertResources { conversions, .. } = &mut choice
                {
                    slot_turn.project(conversions);
                    if conversions
                        .iter()
                        .any(|option| option.id == ConversionId::Declared)
                    {
                        declared.refresh_pending(conversions, &pools, &private, own_turn);
                    }
                }
                let ready = match choice {
                    Choice::GrantResourceful { .. } => {
                        private.inspiration.is_none() || private.excess_inspiration.is_none()
                    }
                    Choice::RestSong { .. } => rest_song::can_heal(&sheet)?,
                    Choice::ConvertWildShape {
                        ref conversions, ..
                    }
                    | Choice::ConvertResources {
                        ref conversions, ..
                    } => !conversions.is_empty(),
                    _ => true,
                };
                choices.push(ChoiceView {
                    id,
                    can_resolve: visible
                        && active_participant
                        && ready
                        && permits_resolution(&effective, &choice),
                    can_skip: active_participant,
                    choice: visible.then_some(choice),
                });
            }
        }
        pending.push(RestView {
            rest_id: row.rest_id,
            kind,
            declared_at: row.declared_at,
            requirements_confirmed: row.requirements_confirmed,
            override_reason: row.override_reason,
            changes: row.changes,
            choices,
        });
    }
    let mut short = rest_rules::preview(
        RestKind::Short,
        edition,
        &sheet,
        &private,
        &references,
        &declared,
    )?;
    rest_rules::prepare_choices(
        &mut tx,
        campaign,
        RestKind::Short,
        &sheet,
        &references,
        &mut short,
    )
    .await?;
    short.pending.extend(
        slot_plans
            .into_iter()
            .map(|plan| Choice::RecoverSpellSlots { plan }),
    );
    let mut long = rest_rules::preview(
        RestKind::Long,
        edition,
        &sheet,
        &private,
        &references,
        &declared,
    )?;
    rest_rules::prepare_choices(
        &mut tx,
        campaign,
        RestKind::Long,
        &sheet,
        &references,
        &mut long,
    )
    .await?;
    for (kind, outcome) in [(RestKind::Short, &mut short), (RestKind::Long, &mut long)] {
        let mut before = Vec::new();
        let mut after = Vec::new();
        for pool in &charges {
            let amount = pool.rest_recovery(kind);
            if amount > 0 {
                before.push(
                    json!({"resourceId":pool.id,"current":pool.current,"maximum":pool.maximum}),
                );
                after.push(json!({"resourceId":pool.id,"current":pool.current + amount,"maximum":pool.maximum}));
            }
        }
        append_charge_changes(outcome, before, after)?;
    }
    let mut short: Preview = short.into();
    let mut long: Preview = long.into();
    if !actor.is_dm {
        for preview in [&mut short, &mut long] {
            visibility.filter(&mut preview.changes.before);
            visibility.filter(&mut preview.changes.after);
        }
    }
    let view = CharacterView {
        membership_epoch: actor.membership_epoch,
        session_id: effective.session_id,
        revision: sheet.revision,
        short,
        long,
        requirements: ByKind::new(|kind| {
            requirements(kind, edition, &sheet, access.playable(), has_pending)
        }),
        attestations: attestations(edition),
        pending,
    };
    tx.commit().await?;
    Ok(Json(view))
}

fn permits_resolution(effective: &policy::Effective, choice: &Choice) -> bool {
    match choice {
        Choice::SpendHitDice { .. } => {
            effective.runtime[&RuntimeAction::SpendResource] && effective.hit_points.heal
        }
        Choice::RestSong { .. } => effective.hit_points.heal,
        Choice::RecoverHitDice { .. }
        | Choice::MeditateForKi { .. }
        | Choice::RecoverSorceryPoints { .. }
        | Choice::RecoverSpellSlots { .. }
        | Choice::RecordPortent { .. }
        | Choice::RecordD20Substitution { .. } => {
            effective.runtime[&RuntimeAction::RecoverResource]
        }
        Choice::ConvertWildShape { .. } | Choice::ConvertResources { .. } => {
            effective.runtime[&RuntimeAction::Convert]
        }
        // The Dungeon Master already declared the rest that granted this opportunity.
        Choice::AcknowledgePreparation { .. }
        | Choice::PrepareSpells { .. }
        | Choice::GrantResourceful { .. }
        | Choice::ReplaceRestProficiency { .. }
        | Choice::RestChoice { .. } => true,
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResolveInput {
    protocol_version: u32,
    command_id: Uuid,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    expected_revision: i32,
    choice_id: Uuid,
    resolution: Resolution,
}

async fn resolve(
    State(pool): State<PgPool>,
    Path((campaign, character, rest)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    input: std::result::Result<Json<ResolveInput>, JsonRejection>,
) -> Result<Json<Value>> {
    let Json(input) =
        input.map_err(|_| Problem::bad("Controlla i dati della scelta di riposo."))?;
    let (mut tx, actor) = begin_mechanics(&pool, &headers, campaign).await?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    let own_turn = if matches!(
        &input.resolution,
        Resolution::ConvertWildShape {
            conversion_id: ConversionId::SlotToWildShape,
            ..
        } | Resolution::ConvertResources { .. }
    ) {
        AbilityCombat::read_own_turn(&mut tx, campaign, character, &actor, true).await?
    } else {
        OwnTurn::Physical
    };
    let (mut sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, true).await?;
    let access = sheet.playable(&mut tx).await?;
    if actor.account_id != sheet.account_id || !access.playable() || actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let mut row = progress(
        &mut tx,
        campaign,
        character,
        Some(actor.joined_at),
        Some(rest),
    )
    .await?
    .pop()
    .ok_or_else(Problem::missing)?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    let skipped = matches!(input.resolution, Resolution::Skip);
    let event_kind = if skipped {
        CHOICE_SKIPPED
    } else {
        CHOICE_RESOLVED
    };
    if let Some(result) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        event_kind,
        &(character, rest, &input),
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(result));
    }
    if super::super::transformation::object::is_effective(&sheet.state) {
        return Err(conflict(
            "rest_unavailable",
            "Il personaggio non può completare il riposo in forma di oggetto.",
        ));
    }
    let effective = policy::effective(&mut tx, campaign, &actor, &access).await?;
    if effective.session_id != input.expected_session_id {
        require_session(&mut tx, campaign, input.expected_session_id).await?;
    }
    require_revision(sheet.revision, input.expected_revision)?;
    let position = row
        .pending_choices
        .iter()
        .position(|row| row.id == input.choice_id)
        .ok_or_else(|| {
            conflict(
                "rest_choice_closed",
                "Questa scelta di riposo è già conclusa.",
            )
        })?;
    let mut choice = row.pending_choices.remove(position).choice;
    let references = owner_references(&mut tx, campaign, &sheet).await?;
    if !skipped && (!choice.retain_visible(&references) || !permits_resolution(&effective, &choice))
    {
        return Err(Problem::forbidden());
    }

    let kind = read_kind(&row.kind)?;
    if !skipped
        && matches!(choice, Choice::ReplaceRestProficiency { .. })
        && !row.requirements_confirmed
    {
        return Err(Problem::conflict(
            "Conferma il completamento del riposo lungo prima di sostituire la competenza.",
        ));
    }
    let mut private = read_private(&mut tx, character).await?;
    if !skipped
        && let Choice::RecordD20Substitution { count, source, .. } = &choice
        && !super::d20_substitution::can_record(&mut tx, &sheet, &references, source, *count)
            .await?
    {
        return Err(Problem::conflict("La fonte dei d20 registrati è cambiata."));
    }
    if !skipped && matches!(choice, Choice::RecoverSpellSlots { .. }) {
        let plans = slot_recovery::plans(&mut tx, kind, &sheet, &references, &private).await?;
        if !slot_recovery::refresh(&mut choice, &plans) {
            return Err(Problem::conflict(
                "Il recupero di slot non è più disponibile.",
            ));
        }
    }
    rest_rules::validate_preparation(
        &mut tx,
        campaign,
        kind,
        &sheet,
        &references,
        &mut choice,
        &input.resolution,
    )
    .await?;
    let resolution = match (&choice, &input.resolution) {
        (_, Resolution::PrepareSpells { changes }) => json!({
            "kind":"prepareSpells", "classesChanged":changes.len(),
        }),
        (_, Resolution::RestChoice { proficiencies, .. }) => json!({
            "kind": "restChoice", "proficiencyCount": proficiencies.len(),
        }),
        (_, Resolution::ReplaceRestProficiency { .. }) => json!({"kind":"replaceRestProficiency"}),
        (_, Resolution::ConvertResources { .. }) => json!({"kind":"convertResources"}),
        (
            Choice::RecordD20Substitution { source, .. },
            Resolution::RecordD20Substitution { results },
        ) => {
            json!({"kind":"recordD20Substitution","source":source,"count":results.len()})
        }
        (
            Choice::RecoverSpellSlots { plan },
            Resolution::RecoverSpellSlots {
                allocations,
                confirmed,
            },
        ) => {
            json!({"kind":"recoverSpellSlots","source":plan.source,"allocations":allocations,"confirmed":confirmed})
        }
        (_, selection) => serde_json::to_value(selection).map_err(|_| Problem::internal())?,
    };
    let before = rest_rules::rest_choice::summarize(&sheet.state);
    let mut outcome = if rest_rules::rest_choice::apply(
        &mut tx,
        campaign,
        kind,
        &mut sheet,
        &references,
        &choice,
        &input.resolution,
    )
    .await?
    {
        Outcome {
            before: json!({"restChoices": before}),
            after: json!({"restChoices": rest_rules::rest_choice::summarize(&sheet.state)}),
            pending: Vec::new(),
        }
    } else {
        let declared = resource_conversions::qualified(&mut tx, &sheet, &references).await?;
        rest_rules::resolve(
            kind,
            row.edition.0,
            &mut sheet,
            &mut private,
            &references,
            &choice,
            input.resolution,
            own_turn,
            &declared,
        )?
    };
    if choice.conversion_options().is_some() {
        outcome.pending.extend(
            slot_recovery::plans(&mut tx, kind, &sheet, &references, &private)
                .await?
                .into_iter()
                .map(|plan| Choice::RecoverSpellSlots { plan }),
        );
    }
    let change = Changes::from_outcome(&outcome);
    row.changes.extend(&change)?;
    let revision = save_outcome(&mut tx, campaign, &sheet, &private, &outcome).await?;
    row.pending_choices.extend(pending_choices(outcome.pending));
    row.save(&mut tx, campaign, character).await?;
    record_event(
        &mut tx,
        campaign,
        &actor,
        GameEvent {
            kind: event_kind,
            session_id: row.session_id,
            character_id: Some(character),
            command_id: Some(meta.command_id),
            before: change.before,
            after: rest_event_after(
                change.after,
                json!({
                    "restId":rest, "restKind":kind, "choiceId":input.choice_id,
                    "resolution":resolution, "pendingChoices":row.pending_choices.len(),
                }),
            )?,
            disclosure: None,
        },
    )
    .await?;
    let result = json!({
        "restId":rest, "revision":revision, "pendingChoices":row.pending_choices.len(),
    });
    complete(&mut tx, campaign, &actor, &meta, &result).await?;
    changed_for_character(
        &mut tx,
        campaign,
        sheet.account_id,
        "character.sheet_changed",
    )
    .await?;
    tx.commit().await?;
    Ok(Json(result))
}
