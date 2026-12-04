mod effects;
mod machine;
mod persistence;
mod references;
mod worker;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, types::Json as DbJson};
use uuid::Uuid;
pub use worker::work_engine;

use super::{Actor, Problem, Result, Tx, changed, game, narrative_notices, program, require_dm};
use machine::{CompiledGraph, State as Machine};
use persistence::{Run, begin_command, save_run};

pub(super) async fn persistence_revision(tx: &mut Tx<'_>, campaign: Uuid) -> Result<i64> {
    begin_command(tx, campaign).await
}

const CHANGED: &str = "narrative.engine";

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/engine/registry", get(registry))
        .route("/engine/validate", axum::routing::post(validate))
        .route("/engine/simulations", axum::routing::post(simulate))
        .route("/engine/runs", get(list).post(start))
        .route("/engine/runs/{id}", get(detail).put(act))
}

async fn registry(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (_tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    require_dm(&actor)?;
    Ok(Json(machine::registry()))
}

#[derive(Deserialize)]
struct Validate {
    graph: Value,
}
async fn validate(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<Validate>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    require_dm(&actor)?;
    let issues = match references::validated(&mut tx, campaign, &actor, &input.graph, false).await?
    {
        Ok(graph) => json!(graph.warnings()),
        Err(errors) => json!(errors),
    };
    Ok(Json(json!({"issues":issues})))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Start {
    #[serde(flatten)]
    command: game::CommandMeta,
    expected_membership_epoch: Uuid,
    expected_program_revision: i64,
    document_id: Uuid,
    revision: Uuid,
    source: String,
    #[serde(default)]
    all: bool,
    #[serde(default)]
    recipients: Vec<program::Audience>,
    #[serde(default)]
    notice: narrative_notices::NoticePolicy,
}

async fn start(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<Start>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    require_dm(&actor)?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    if let Some(done) = game::reserve(
        &mut tx,
        campaign,
        &actor,
        &input.command,
        "narrative.engine.start",
        &input,
    )
    .await?
    {
        return Ok(Json(done));
    }
    input.notice.validate()?;
    if !matches!(input.source.as_str(), "draft" | "published")
        || matches!(input.notice.mode.as_str(), "cinematic" | "forced_live")
    {
        return Err(Problem::bad(
            "Scegli una revisione e una modalità per le richieste.",
        ));
    }
    narrative_notices::allow_communication(&mut tx, campaign).await?;
    if begin_command(&mut tx, campaign).await? != input.expected_program_revision {
        return Err(Problem::conflict(
            "La Diretta è cambiata. Aggiorna il pubblico prima di avviare.",
        ));
    }
    // Acquire the inventory writer lease before effects can touch sheets or the outbox.
    game::inventory::lock_campaign(&mut tx, campaign, true).await?;
    check_capacity(&mut tx, campaign, &actor, false).await?;
    let recipients =
        program::resolve_audience(&mut tx, campaign, input.all, &input.recipients).await?;
    let participants: Vec<Uuid> = recipients
        .iter()
        .map(|r| {
            r.character_id.ok_or_else(|| {
                Problem::bad("Seleziona un personaggio attivo per ogni destinatario.")
            })
        })
        .collect::<Result<_>>()?;
    let content = references::revision(
        &mut tx,
        campaign,
        input.document_id,
        input.revision,
        Some(&input.source),
        true,
    )
    .await?;
    let raw = content
        .experience
        .ok_or_else(|| Problem::bad("Seleziona un’esperienza interattiva."))?;
    let graph = references::validated(&mut tx, campaign, &actor, &raw, true)
        .await?
        .map_err(blocked_definition)?;
    let now = now_ms(&mut tx).await?;
    let machine = Machine::start(&graph, participants, now).map_err(machine_error)?;
    let mut run = Run::new(
        campaign,
        &actor,
        content.title,
        Some(input.revision),
        raw,
        machine,
        input.notice,
    );
    run.insert(&mut tx).await?;
    for target in recipients {
        sqlx::query("INSERT INTO grimoria.narrative_run_members(run_id,campaign_id,character_id,account_id,joined_at,expected_publication)
            VALUES($1,$2,$3,$4,$5,(SELECT publication_id FROM grimoria.narrative_targets WHERE campaign_id=$2 AND account_id=$4 AND is_current))")
            .bind(run.id).bind(campaign).bind(target.character_id).bind(target.account_id).bind(target.joined_at).execute(&mut *tx).await?;
    }
    run.advance(&mut tx, &graph, now).await?;
    save_run(
        &mut tx,
        &mut run,
        Some(actor.account_id),
        Some(input.command.command_id),
    )
    .await?;
    let result = json!({"id":run.id,"revision":run.revision});
    game::complete(&mut tx, campaign, &actor, &input.command, &result).await?;
    tx.commit().await?;
    Ok(Json(result))
}

fn blocked_definition(issues: Vec<Value>) -> Problem {
    Problem::bad(
        issues
            .first()
            .and_then(|i| i["message"].as_str())
            .unwrap_or("Correggi gli errori indicati nell’esperienza."),
    )
}
fn machine_error(error: impl std::fmt::Display) -> Problem {
    Problem::conflict(&error.to_string())
}
async fn now_ms(tx: &mut Tx<'_>) -> Result<i64> {
    Ok(
        sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
            .fetch_one(&mut **tx)
            .await?,
    )
}

async fn check_capacity(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    simulation: bool,
) -> Result<()> {
    // Writers hold the campaign Program or private simulation lock before checking.
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM grimoria.narrative_runs WHERE campaign_id=$1 AND NOT finished AND (simulation_graph IS NOT NULL)=$2 AND (NOT $2 OR author_id=$3)")
        .bind(campaign).bind(simulation).bind(actor.account_id).fetch_one(&mut **tx).await?;
    if count >= if simulation { 8 } else { 32 } {
        return Err(Problem::bad(
            "Concludi una delle esecuzioni aperte prima di avviarne un’altra.",
        ));
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Simulate {
    #[serde(flatten)]
    command: game::CommandMeta,
    expected_membership_epoch: Uuid,
    graph: Value,
    title: String,
    participants: Option<usize>,
}
async fn simulate(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<Simulate>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    require_dm(&actor)?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    let count = input.participants.unwrap_or(2);
    if !(1..=8).contains(&count)
        || input.title.trim().is_empty()
        || input.title.chars().count() > 160
    {
        return Err(Problem::bad(
            "Indica un titolo e da 1 a 8 partecipanti di prova.",
        ));
    }
    if let Some(done) =
        persistence::reserve_simulation(&mut tx, campaign, &actor, &input.command, &input).await?
    {
        return Ok(Json(done));
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 551))")
        .bind(format!("{campaign}:{}", actor.account_id))
        .execute(&mut *tx)
        .await?;
    check_capacity(&mut tx, campaign, &actor, true).await?;
    let graph = references::validated(&mut tx, campaign, &actor, &input.graph, false)
        .await?
        .map_err(blocked_definition)?;
    let now = now_ms(&mut tx).await?;
    let state =
        Machine::start(&graph, graph.simulation_participants(count), now).map_err(machine_error)?;
    let mut run = Run::new(
        campaign,
        &actor,
        input.title,
        None,
        input.graph,
        state,
        Default::default(),
    );
    run.insert(&mut tx).await?;
    run.advance(&mut tx, &graph, now).await?;
    save_run(&mut tx, &mut run, Some(actor.account_id), None).await?;
    let result = json!({"id":run.id,"revision":run.revision});
    persistence::complete_simulation(&mut tx, campaign, &actor, &input.command, &result).await?;
    tx.commit().await?;
    Ok(Json(result))
}

#[derive(Deserialize)]
struct RunPage {
    before: Option<Uuid>,
    limit: Option<u16>,
}
async fn list(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    axum::extract::Query(page): axum::extract::Query<RunPage>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    let limit = page.limit.unwrap_or(64);
    if !(1..=64).contains(&limit) {
        return Err(Problem::bad("Scegli una pagina da 1 a 64 esecuzioni."));
    }
    let cursor = match page.before {
        Some(id) => Some(persistence::cursor(&mut tx, campaign, &actor, id).await?),
        None => None,
    };
    let mut items = persistence::views(
        &mut tx,
        campaign,
        &actor,
        None,
        cursor,
        i64::from(limit) + 1,
    )
    .await?;
    let more = items.len() > usize::from(limit);
    items.truncate(usize::from(limit));
    let next = items
        .last()
        .and_then(|item| item["id"].as_str())
        .filter(|_| more);
    Ok(Json(json!({"items":items,"nextCursor":next})))
}
async fn detail(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    Ok(Json(
        persistence::views(&mut tx, campaign, &actor, Some(id), None, 1)
            .await?
            .pop()
            .ok_or_else(Problem::missing)?,
    ))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Control {
    #[serde(flatten)]
    command: game::CommandMeta,
    expected_membership_epoch: Uuid,
    expected_revision: i64,
    action: String,
    participant_id: Option<Uuid>,
    activation_id: Option<String>,
    value: Option<Value>,
}

async fn act(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Control>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    let real = persistence::lock_real_program(&mut tx, campaign, id).await?;
    let mut run = Run::load(&mut tx, campaign, id).await?;
    let player = run.authorize(&mut tx, &actor).await?;
    let done = if real {
        game::reserve(
            &mut tx,
            campaign,
            &actor,
            &input.command,
            "narrative.engine.control",
            &(id, &input),
        )
        .await?
    } else {
        persistence::reserve_simulation(&mut tx, campaign, &actor, &input.command, (id, &input))
            .await?
    };
    if let Some(done) = done {
        return Ok(Json(done));
    }
    let current = player.map_or(run.revision, |(_, revision)| revision);
    if current != input.expected_revision {
        return Err(Problem::conflict(
            "L’esperienza è cambiata. Rileggi lo stato prima di proseguire.",
        ));
    }
    let graph = CompiledGraph::compile(run.graph.clone()).map_err(|_| Problem::internal())?;
    let now = now_ms(&mut tx).await?;
    run.verify_authority(&mut tx, now).await?;
    if run.state.authority_suspended() && input.action == "resume" && actor.is_dm {
        run.resume_as(&mut tx, &actor).await?;
    }
    run.reconcile_audience(&mut tx, &graph, now).await?;
    let role = if let Some((participant, _)) = player {
        if !matches!(
            input.action.as_str(),
            "respond" | "reveal" | "abstain" | "decline"
        ) || input.participant_id.is_some_and(|p| p != participant)
        {
            return Err(Problem::forbidden());
        }
        narrative_notices::allow_communication(&mut tx, campaign).await?;
        machine::Actor::Player(participant)
    } else if run.simulation()
        && (matches!(input.action.as_str(), "respond" | "abstain" | "decline")
            || (input.action == "reveal"
                && input.participant_id.is_some_and(|id| {
                    run.state
                        .player_view(id)
                        .is_some_and(|v| v["interaction"]["mode"] == "player")
                })))
    {
        machine::Actor::Player(
            input
                .participant_id
                .ok_or_else(|| Problem::bad("Scegli un partecipante della simulazione."))?,
        )
    } else {
        machine::Actor::Staff
    };
    if !run.simulation()
        && matches!(
            input.action.as_str(),
            "rollResult" | "rollCancelled" | "sequenceResult"
        )
    {
        return Err(Problem::forbidden());
    }
    if input.action == "reclaim" && actor.is_dm && !run.simulation() {
        effects::reclaim(
            &mut tx,
            &run,
            input.participant_id,
            input.activation_id.as_deref(),
        )
        .await?;
        let session = game::live_session(&mut tx, campaign).await?;
        game::record_event(&mut tx,campaign,&actor,game::GameEvent{kind:"narrative.engine.reclaimed",session_id:session,character_id:None,
            command_id:Some(input.command.command_id),before:Value::Null,after:json!({"runId":id,"revision":run.revision,"participantId":input.participant_id}),disclosure:None}).await?;
    } else {
        let mut action = json!({"action":input.action});
        if let Some(value) = &input.value {
            action["value"] = value.clone();
        }
        if let Some(id) = &input.activation_id {
            action["activationId"] = json!(id);
        }
        if let Some(id) = input.participant_id
            && player.is_none()
            && matches!(
                input.action.as_str(),
                "revoke" | "rollResult" | "rollCancelled" | "sequenceResult" | "reveal" | "correct"
            )
        {
            action["participantId"] = json!(id);
        }
        let action = serde_json::from_value(action)
            .map_err(|_| Problem::bad("Indica un intervento valido per questo blocco."))?;
        run.state
            .apply(&graph, role, action, now)
            .map_err(machine_error)?;
        if input.action == "revoke" && !run.simulation() {
            run.revoke(&mut tx, input.participant_id.ok_or_else(Problem::missing)?)
                .await?;
        }
    }
    if !run.simulation() && run.state.status() == "running" {
        worker::consume(&mut tx, &mut run, &graph, now).await?;
    }
    run.advance(&mut tx, &graph, now).await?;
    save_run(
        &mut tx,
        &mut run,
        Some(actor.account_id),
        Some(input.command.command_id),
    )
    .await?;
    let revision = if let Some((p, _)) = player {
        sqlx::query_scalar("SELECT revision FROM grimoria.narrative_run_members WHERE run_id=$1 AND character_id=$2")
        .bind(id).bind(p).fetch_one(&mut *tx).await?
    } else {
        run.revision
    };
    let result = json!({"id":id,"revision":revision});
    if real {
        game::complete(&mut tx, campaign, &actor, &input.command, &result).await?;
    } else {
        persistence::complete_simulation(&mut tx, campaign, &actor, &input.command, &result)
            .await?;
    }
    tx.commit().await?;
    Ok(Json(result))
}

/// Serialize an engine-linked physical result with its deadline and competing DM controls.
/// Ordinary rolls do not acquire a Program lock.
pub(in crate::platform) async fn lock_roll_run(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    roll: Uuid,
    character: Uuid,
) -> Result<Option<(Uuid, String)>> {
    let source:Option<(Uuid,String)>=sqlx::query_as(
        "SELECT e.run_id,e.activation_id FROM grimoria.narrative_run_effects e JOIN grimoria.narrative_runs r ON r.id=e.run_id
         WHERE r.campaign_id=$1 AND e.output_id=$2 AND e.character_id=$3 AND e.kind='roll'")
        .bind(campaign).bind(roll).bind(character).fetch_optional(&mut **tx).await?;
    if source.is_some() {
        begin_command(tx, campaign).await?;
        game::inventory::lock_campaign(tx, campaign, true).await?;
    }
    Ok(source)
}

pub(in crate::platform) struct PhysicalResult {
    pub source: (Uuid, String),
    pub character: Uuid,
    pub total: Option<i32>,
    pub revision: i32,
    pub observed_ms: i64,
    pub command: Uuid,
}

pub(in crate::platform) async fn apply_physical_result(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    result: PhysicalResult,
) -> Result<()> {
    let (id, activation_id) = result.source;
    let mut run = Run::load(tx, campaign, id).await?;
    run.verify_authority(tx, result.observed_ms).await?;
    if run.state.authority_suspended() {
        return Err(Problem::conflict(
            "L’esperienza è sospesa. Il Dungeon Master può riprenderla dal monitor.",
        ));
    }
    let graph = CompiledGraph::compile(run.graph.clone()).map_err(|_| Problem::internal())?;
    run.reconcile_audience(tx, &graph, result.observed_ms)
        .await?;
    let participant_id = result.character;
    if !run.state.participants().contains(&participant_id) {
        return Err(Problem::missing());
    }
    let action = match result.total {
        Some(value) => machine::Action::RollResult {
            activation_id: activation_id.clone(),
            participant_id,
            value,
        },
        None => machine::Action::RollCancelled {
            activation_id: activation_id.clone(),
            participant_id,
        },
    };
    match run
        .state
        .apply(&graph, machine::Actor::Staff, action, result.observed_ms)
    {
        Ok(()) => {}
        Err(error)
            if result.total.is_none()
                && matches!(error.code, "run_not_active" | "stale_activation") => {}
        Err(error) => return Err(machine_error(error)),
    }
    sqlx::query("UPDATE grimoria.narrative_run_effects SET waiting=false,domain_revision=$4 WHERE run_id=$1 AND activation_id=$2 AND character_id=$3 AND kind='roll'")
        .bind(id).bind(activation_id).bind(participant_id).bind(result.revision).execute(&mut **tx).await?;
    save_run(tx, &mut run, Some(actor.account_id), Some(result.command)).await
}
