//! An encounter owns initiative and creature instances. Character state stays in its domain.
mod activation;
mod bound_creature_calls;
mod commands;
mod created_objects;
mod creature_action_results;
mod creature_actions;
mod creature_cones;
pub(super) mod creature_focus;
mod creature_movement;
mod creature_sphere;
mod creature_stats;
mod damage_reactions;
pub(in crate::platform) mod effect_saves;
mod grapples;
pub(in crate::platform) mod help;
pub(in crate::platform) mod hit_reactions;
mod initiative;
mod item_attack_replacement;
mod item_cleansing;
mod library;
mod typed_hit_feats;
pub(in crate::platform) use library::{TrackedCastingTarget, tracked_casting_targets};
mod model;
mod mounted;
pub(in crate::platform) mod physical_save_dice;
mod projection;
mod retaliations;
mod rules;
mod scene_branches;
mod sidekick;
mod spell_effects;
mod summons;
pub(in crate::platform) use summons::{available_variant_ids, confirm_recast};
pub(in crate::platform) mod suppression;
mod survivor_advancement;
mod survivor_talents;
mod turns;
mod vehicles;
mod webs;

use super::{Problem, Result, events, game, narrative_rolls, options, runtime_timing};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    routing::{get, post},
};
pub(super) use initiative::lock_roll;
use model::{Encounter, Phase};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction, types::Json as DbJson};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;
type Tx<'a> = Transaction<'a, Postgres>;
pub(in crate::platform) use activation::{AbilityCombat, AbilityTurn, OwnTurn};
pub(in crate::platform) use created_objects::validate_created_spell_material;
pub(in crate::platform) use creature_action_results::{
    Recipient as CreatureActionRecipient, register as register_creature_action_damage,
};
pub(in crate::platform) use creature_actions::{
    TEMPORARY_DURATION, TEMPORARY_ORIGIN, clear_temporary_duration,
};
pub(in crate::platform) use spell_effects::{
    CastAttackCreature, CastCreatureEffect, CreatureFormChoice, apply_cast_creature_effect,
    cast_creature_effect_targets, lock_concentration_forms, reselect_creature_forms,
    retire_concentration, stabilize_concentration_forms, transformation_challenge,
    visible_cast_attack_creatures,
};
pub(in crate::platform) use summons::object_form;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/campaigns/{campaign}/combat", get(snapshot))
        .route(
            "/api/v1/campaigns/{campaign}/created-objects",
            get(created_objects::campaign_view).post(created_objects::campaign_command),
        )
        .route(
            "/api/v1/campaigns/{campaign}/combat/summons",
            get(summons::options),
        )
        .route(
            "/api/v1/campaigns/{campaign}/combat/commands",
            post(command),
        )
        .route("/api/v1/campaigns/{campaign}/combat/preview", post(preview))
        .merge(physical_save_dice::routes())
        .route("/api/v1/campaigns/{campaign}/combat/{id}", get(encounter))
        .route(
            "/api/v1/campaigns/{campaign}/combat/scene-branches",
            get(scene_branches::list_current),
        )
        .route(
            "/api/v1/campaigns/{campaign}/combat/{id}/scene-branches",
            get(scene_branches::list),
        )
        .route(
            "/api/v1/campaigns/{campaign}/combat/{id}/history",
            get(history),
        )
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Command {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_revision: i32,
    encounter_id: Option<Uuid>,
    kind: String,
    #[serde(default)]
    payload: Value,
}
#[derive(Clone)]
struct Stored {
    revision: i32,
    session: Uuid,
    definition: Option<Uuid>,
    definition_revision: Option<i32>,
    roll: Option<Uuid>,
    enc: Encounter,
    object_characters: BTreeSet<Uuid>,
    bound_creature_controllers: BTreeMap<Uuid, Uuid>,
    settled_cast_effects: Vec<Uuid>,
}
struct Scope<'a> {
    campaign: Uuid,
    actor: &'a game::GameActor,
    cmd: Option<Uuid>,
}
impl Scope<'_> {
    async fn log(
        &self,
        tx: &mut Tx<'_>,
        s: &Stored,
        kind: &'static str,
        mut data: Value,
    ) -> Result<()> {
        data["encounterId"] = json!(s.enc.id);
        data["revision"] = json!(s.revision);
        data["_dmDetails"] = json!(true);
        game::record_event(
            tx,
            self.campaign,
            self.actor,
            game::GameEvent {
                kind,
                session_id: Some(s.session),
                character_id: None,
                command_id: self.cmd,
                before: Value::Null,
                after: data,
                disclosure: None,
            },
        )
        .await?;
        Ok(())
    }
}
impl Stored {
    fn controller(&self, participant: &Value) -> Option<Uuid> {
        model::uid(participant, "controller").or_else(|| {
            self.bound_creature_controllers
                .get(&model::uid(participant, "id")?)
                .copied()
        })
    }

    fn is_object(&self, id: Uuid) -> bool {
        self.enc.participant(id).is_ok_and(|member| {
            game::transformation::object::is_effective(member)
                || model::uid(member, "characterId")
                    .is_some_and(|id| self.object_characters.contains(&id))
        })
    }

    fn is_acting(&self, id: Uuid) -> bool {
        self.enc.is_acting(id) && !self.is_object(id)
    }

    async fn refresh_object_turns(&mut self, tx: &mut Tx<'_>, campaign: Uuid) -> Result<()> {
        self.object_characters.clear();
        let characters: Vec<_> = self
            .enc
            .participants
            .iter()
            .filter_map(|row| model::uid(row, "characterId"))
            .collect();
        if !characters.is_empty() {
            self.object_characters = sqlx::query_scalar(
                "SELECT character_id FROM grimoria.character_sheets
                 WHERE campaign_id=$1 AND character_id=ANY($2)
                   AND state#>'{transformation,object}' IS NOT NULL AND state#>'{transformation,suspended}' IS NULL",
            ).bind(campaign).bind(characters).fetch_all(&mut **tx).await?.into_iter().collect();
        }
        if self
            .enc
            .legendary_window
            .as_ref()
            .is_some_and(|window| self.is_object(window.participant))
        {
            self.enc.legendary_window = None;
        }
        Ok(())
    }

    fn context<'a>(&self, s: &Scope<'a>) -> rules::Context<'a> {
        rules::Context {
            campaign: s.campaign,
            encounter: self.enc.id,
            session: self.session,
            actor: s.actor,
            command_id: s.cmd,
            running: self.enc.active_visit(),
            revised_movement: self.enc.revised_movement,
            turn_members: self
                .enc
                .turn_members
                .iter()
                .copied()
                .filter(|id| self.is_acting(*id))
                .collect(),
            frontier: self.enc.frontier,
            bound_creature_controllers: self.bound_creature_controllers.clone(),
        }
    }
    async fn reconcile(
        &mut self,
        tx: &mut Tx<'_>,
        campaign: Uuid,
        reconcile_suppression: bool,
    ) -> Result<()> {
        spell_effects::reconcile(tx, campaign, self).await?;
        creature_focus::reconcile(tx, campaign, self).await?;
        summons::reconcile(tx, campaign, self).await?;
        if reconcile_suppression {
            suppression::reconcile(tx, campaign, self).await?;
        }
        self.refresh_object_turns(tx, campaign).await?;
        self.bound_creature_controllers =
            bound_creature_calls::controllers(tx, campaign, self).await?;
        Ok(())
    }
    async fn persist(&mut self, tx: &mut Tx<'_>) -> Result<()> {
        mounted::reconcile(self);
        self.revision = sqlx::query_scalar(
            "UPDATE grimoria.combat_encounters SET state=$2, roll_id=$3, revision=GREATEST(revision+1,$5),
              ended_at=CASE WHEN $4 THEN COALESCE(ended_at,clock_timestamp()) END
              WHERE id=$1 RETURNING revision",
        )
        .bind(self.enc.id)
        .bind(DbJson(&self.enc))
        .bind(self.roll)
        .bind(self.enc.phase == Phase::Concluded)
        .bind(self.revision)
        .fetch_one(&mut **tx)
        .await?;
        if !self.settled_cast_effects.is_empty() {
            sqlx::query("UPDATE grimoria.magic_cast_creature_effects SET settled=true WHERE effect_id=ANY($1)")
                .bind(&self.settled_cast_effects).execute(&mut **tx).await?;
            self.settled_cast_effects.clear();
        }
        Ok(())
    }
}
async fn load(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    id: Option<Uuid>,
    lock: bool,
) -> Result<Option<Stored>> {
    load_inner(tx, campaign, id, lock, true).await
}

async fn load_inner(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    id: Option<Uuid>,
    lock: bool,
    reconcile_suppression: bool,
) -> Result<Option<Stored>> {
    let mut stored = read_stored(tx, campaign, id, lock).await?;
    if let Some(stored) = stored.as_mut()
        && stored.enc.phase != Phase::Concluded
    {
        stored
            .reconcile(tx, campaign, reconcile_suppression)
            .await?;
    }
    Ok(stored)
}

async fn read_stored(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    id: Option<Uuid>,
    lock: bool,
) -> Result<Option<Stored>> {
    const FIELDS: &str = "SELECT revision,session_id,definition_id,definition_revision,roll_id,state FROM grimoria.combat_encounters WHERE campaign_id=$1 AND ((id=$2) OR ($2 IS NULL AND ended_at IS NULL))";
    let query = if lock {
        format!("{FIELDS} FOR UPDATE")
    } else {
        FIELDS.into()
    };
    type Record = (
        i32,
        Uuid,
        Option<Uuid>,
        Option<i32>,
        Option<Uuid>,
        DbJson<Encounter>,
    );
    let stored = sqlx::query_as::<_, Record>(sqlx::AssertSqlSafe(query))
        .bind(campaign)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .map(
            |(revision, session, definition, definition_revision, roll, DbJson(enc))| Stored {
                revision,
                session,
                definition,
                definition_revision,
                roll,
                enc,
                object_characters: BTreeSet::new(),
                bound_creature_controllers: BTreeMap::new(),
                settled_cast_effects: Vec::new(),
            },
        );
    Ok(stored)
}

pub(in crate::platform) async fn notify_character_object_transition(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    was_object: bool,
    still_object: bool,
) -> Result<()> {
    if was_object == still_object {
        return Ok(());
    }
    let Some(mut after) = read_stored(tx, campaign, None, false)
        .await?
        .filter(|stored| {
            stored
                .enc
                .participants
                .iter()
                .any(|row| model::uid(row, "characterId") == Some(character))
        })
    else {
        return Ok(());
    };
    after.refresh_object_turns(tx, campaign).await?;
    let mut before = after.clone();
    if was_object {
        before.object_characters.insert(character);
    } else {
        before.object_characters.remove(&character);
    }
    projection::notify(tx, campaign, Some(&before), Some(&after)).await
}

pub(in crate::platform) async fn bound_creature_bearer_finalized(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    character: Uuid,
    death_event: Uuid,
) -> Result<()> {
    let Some(mut stored) = load(tx, campaign, None, true).await? else {
        return Ok(());
    };
    let Some(bearer) = stored
        .enc
        .participants
        .iter()
        .find(|row| model::uid(row, "characterId") == Some(character))
        .and_then(|row| model::uid(row, "id"))
    else {
        return Ok(());
    };
    let scope = Scope {
        campaign,
        actor,
        cmd: None,
    };
    let before = stored.clone();
    if bound_creature_calls::on_death(tx, &scope, &mut stored, bearer, Some(death_event)).await? {
        grapples::reconcile(tx, &scope, &mut stored).await?;
        stored.persist(tx).await?;
        projection::notify(tx, campaign, Some(&before), Some(&stored)).await?;
    }
    Ok(())
}

pub(super) async fn attack_conditions(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    encounter: Uuid,
    participant: Uuid,
) -> Result<(String, game::effects::attacks::Conditions)> {
    let active = load(tx, campaign, Some(encounter), true)
        .await?
        .filter(|stored| stored.session == session && stored.enc.phase != Phase::Concluded)
        .ok_or_else(Problem::missing)?;
    let target = active.enc.participant(participant)?;
    if !suppression::present(target) || game::transformation::object::is_effective(target) {
        return Err(Problem::missing());
    }
    if target["kind"] == "character" {
        return Err(Problem::bad(
            "Per un personaggio usa la scheda come bersaglio.",
        ));
    }
    let effects = game::effects::combat::Effects::read(target.get("ruleEffects"))?;
    let name = target["name"].as_str().ok_or_else(Problem::internal)?;
    Ok((name.to_owned(), effects.attack_conditions()))
}
fn check_revision(current: i32, expected: i32) -> Result<()> {
    if current != expected {
        Err(Problem::conflict(
            "L’incontro o la definizione è cambiato. Controlla lo stato aggiornato prima di riprovare.",
        ))
    } else {
        Ok(())
    }
}
#[derive(Deserialize)]
struct SnapshotQuery {
    scope: Option<String>,
}
async fn encounter(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    h: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = game::begin(&db, &h, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::missing());
    }
    let s = load(&mut tx, campaign, Some(id), false)
        .await?
        .ok_or_else(Problem::missing)?;
    let suspended = !super::catalog::provenance::conflicts(&mut tx, campaign)
        .await?
        .is_empty();
    if suspended && s.enc.phase != Phase::Concluded {
        return Err(super::catalog::provenance::problem());
    }
    let result = projection::read(
        &mut tx,
        &Scope {
            campaign,
            actor: &actor,
            cmd: None,
        },
        &s,
        !suspended,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(result))
}
async fn snapshot(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    Query(q): Query<SnapshotQuery>,
    h: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = game::begin(&db, &h, campaign).await?;
    let suspended = !super::catalog::provenance::conflicts(&mut tx, campaign)
        .await?
        .is_empty();
    if suspended && !actor.is_dm {
        return Err(super::catalog::provenance::problem());
    }
    let scope = Scope {
        campaign,
        actor: &actor,
        cmd: None,
    };
    let mut out = json!({"membershipEpoch":actor.membership_epoch,"sessionId":game::live_session(&mut tx,campaign).await?,"active":null});
    if actor.is_dm && q.scope.as_deref() != Some("active") {
        out["definitions"] = json!(library::list(&mut tx, campaign).await?);
        let concluded:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',id,'title',state->>'title','round',state->'round','endedAt',ended_at)
             FROM grimoria.combat_encounters WHERE campaign_id=$1 AND ended_at IS NOT NULL
             ORDER BY ended_at DESC,id DESC LIMIT 30").bind(campaign).fetch_all(&mut *tx).await?;
        out["concluded"] = json!(concluded);
    }
    if suspended {
        out["mechanicsSuspended"] = json!(true);
    } else if let Some(s) = load(&mut tx, campaign, None, false).await? {
        out["active"] = projection::read(&mut tx, &scope, &s, true).await?;
    }
    tx.commit().await?;
    Ok(Json(out))
}
async fn command(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    h: HeaderMap,
    Json(c): Json<Command>,
) -> Result<Json<Value>> {
    runtime_timing::command("received", c.command_id, None);
    let (mut tx, actor) = game::begin_mechanics(&db, &h, campaign).await?;
    game::require_enrollment(&actor, c.expected_membership_epoch)?;
    if !actor.is_dm
        && !matches!(
            c.kind.as_str(),
            "economy"
                | "withdrawHelp"
                | "dismissSummon"
                | "escapeCreatureWeb"
                | "endCreatureForm"
                | "scheduleBoundCreatureCall"
                | "dismissBoundCreatureCall"
        )
        && !creature_focus::accepts_player(&c.kind)
    {
        return Err(Problem::forbidden());
    }
    let session = game::require_session(&mut tx, campaign, c.expected_session_id).await?;
    let scope = Scope {
        campaign,
        actor: &actor,
        cmd: Some(c.command_id),
    };
    let meta = game::CommandMeta {
        protocol_version: c.protocol_version,
        command_id: c.command_id,
    };
    let library = matches!(c.kind.as_str(), "saveDefinition" | "duplicateDefinition");
    let new = c.kind == "startEncounter";
    let parked_end = c.kind == "endParkedSummon";
    // Encounter reconciliation can end a cone and release effects on several sheets.
    // Acquire the concentration lease before taking the encounter row lock.
    if !library && !new {
        game::concentration::lock(&mut tx, campaign).await?;
    }
    if matches!(
        c.kind.as_str(),
        "summon" | "attestSummonProperty" | "recoverSummon"
    ) {
        game::inventory::lock_campaign(&mut tx, campaign, true).await?;
    } else if !actor.is_dm
        || matches!(
            c.kind.as_str(),
            "startTurns"
                | "nextTurn"
                | "skipTurn"
                | "prepareItemAttackReplacement"
                | "cleanseItemCondition"
                | "bindCreatureCall"
                | "reattestCreatureCall"
                | "scheduleBoundCreatureCall"
                | "placeBoundCreatureCall"
                | "attestBoundCreatureElapsedTime"
                | "attestBoundCreatureReformation"
                | "transferBoundCreatureCall"
                | "dismissBoundCreatureCall"
        )
    {
        game::inventory::lock_campaign(&mut tx, campaign, false).await?;
    }
    if parked_end && (c.encounter_id.is_some() || c.expected_revision != 0) {
        return Err(Problem::bad(
            "La cessazione dell’evocazione in pausa appartiene alla campagna.",
        ));
    }
    if new {
        // Serialize the empty-to-active transition while retaining the platform campaign lease.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,58))")
            .bind(campaign.to_string())
            .execute(&mut *tx)
            .await?;
    }
    let mut stored = if library || new || parked_end {
        None
    } else {
        let id = c
            .encounter_id
            .ok_or_else(|| Problem::bad("Seleziona un incontro."))?;
        Some(
            load(&mut tx, campaign, Some(id), true)
                .await?
                .ok_or_else(Problem::missing)?,
        )
    };
    if !actor.is_dm {
        let s = stored.as_ref().ok_or_else(Problem::missing)?;
        let viewer = projection::viewers(&mut tx, campaign)
            .await?
            .into_iter()
            .find(|v| v.account == actor.account_id && projection::enrolled(s, v))
            .ok_or_else(Problem::missing)?;
        let member = s
            .enc
            .participant(model::required(&c.payload, "participantId")?)?;
        if !projection::owns(s, member, &viewer) {
            return Err(Problem::missing());
        }
    }
    if let Some(done) =
        game::reserve(&mut tx, campaign, &actor, &meta, "combat.command", &c).await?
    {
        return Ok(Json(done));
    }
    runtime_timing::command("authorized", c.command_id, None);
    let outcome = if parked_end {
        let detail = summons::end_parked(&mut tx, &scope, &c.payload).await?;
        game::record_event(
            &mut tx,
            campaign,
            &actor,
            game::GameEvent {
                kind: "combat.command",
                session_id: session,
                character_id: None,
                command_id: Some(c.command_id),
                before: Value::Null,
                after: json!({"operation":"endParkedSummon","summon":detail,"_dmDetails":true}),
                disclosure: None,
            },
        )
        .await?;
        detail
    } else if library {
        let result = library::save(&mut tx, campaign, &actor, &c).await?;
        game::record_event(
            &mut tx,
            campaign,
            &actor,
            game::GameEvent {
                kind: "combat.definition.saved",
                session_id: session,
                character_id: None,
                command_id: scope.cmd,
                before: Value::Null,
                after: result.clone(),
                disclosure: None,
            },
        )
        .await?;
        events::changed_for_dms(&mut tx, campaign, "combat.library").await?;
        result
    } else if new {
        let session = session
            .ok_or_else(|| Problem::conflict("Apri una sessione per avviare l’incontro."))?;
        let s = library::start(&mut tx, campaign, session, &actor, &c).await?;
        scope
            .log(
                &mut tx,
                &s,
                "combat.encounter.started",
                json!({"definitionId":s.definition,"definitionRevision":s.definition_revision}),
            )
            .await?;
        projection::notify(&mut tx, campaign, None, Some(&s)).await?;
        json!({"id":s.enc.id,"revision":s.revision})
    } else {
        let s = stored.as_mut().ok_or_else(Problem::missing)?;
        if session != Some(s.session) || s.enc.phase == Phase::Concluded {
            return Err(Problem::conflict("Questo incontro è concluso."));
        }
        let pid = model::uid(&c.payload, "participantId");
        let expected = if actor.is_dm {
            s.revision
        } else {
            rules::action_revision(s.enc.participant(pid.ok_or_else(Problem::missing)?)?)
        };
        check_revision(expected, c.expected_revision)?;
        let before = s.clone();
        s.revision = s
            .revision
            .checked_add(1)
            .ok_or_else(|| Problem::conflict("Limite delle revisioni raggiunto."))?;
        commands::apply(&mut tx, &scope, s, &c).await?;
        crate::platform::combat::creature_cones::reconcile(&mut tx, &scope, s).await?;
        grapples::reconcile(&mut tx, &scope, s).await?;
        s.bound_creature_controllers =
            bound_creature_calls::controllers(&mut tx, campaign, s).await?;
        s.persist(&mut tx).await?;
        projection::notify(&mut tx, campaign, Some(&before), Some(s)).await?;
        let revision = if actor.is_dm {
            s.revision
        } else {
            rules::action_revision(s.enc.participant(pid.ok_or_else(Problem::missing)?)?)
        };
        json!({"id":s.enc.id,"revision":revision})
    };
    game::complete(&mut tx, campaign, &actor, &meta, &outcome).await?;
    let revision = outcome["revision"]
        .as_i64()
        .and_then(|v| i32::try_from(v).ok());
    runtime_timing::command("commit_started", c.command_id, revision);
    tx.commit().await?;
    runtime_timing::command("committed", c.command_id, revision);
    Ok(Json(outcome))
}
#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    offset: i64,
}
async fn history(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    Query(page): Query<Page>,
    h: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = game::begin(&db, &h, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::missing());
    }
    if page.offset < 0 {
        return Err(Problem::bad("Pagina non valida."));
    }
    let mut items = projection::history(&mut tx, campaign, id, page.offset).await?;
    let next = (items.len() > 30).then(|| page.offset.saturating_add(30));
    items.truncate(30);
    tx.commit().await?;
    Ok(Json(json!({"items":items,"nextOffset":next})))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Preview {
    protocol_version: u32,
    expected_membership_epoch: Uuid,
    expected_session_id: Option<Uuid>,
    expected_revision: i32,
    encounter_id: Uuid,
    kind: String,
    payload: Value,
}
async fn preview(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    h: HeaderMap,
    Json(c): Json<Preview>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = game::begin_mechanics(&db, &h, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::missing());
    }
    if c.protocol_version != 1 || !matches!(c.kind.as_str(), "creatureHp" | "creatureAttackMode") {
        return Err(Problem::bad("Anteprima non disponibile."));
    }
    game::require_enrollment(&actor, c.expected_membership_epoch)?;
    game::require_session(&mut tx, campaign, c.expected_session_id).await?;
    let s = load(&mut tx, campaign, Some(c.encounter_id), false)
        .await?
        .filter(|s| s.enc.phase != Phase::Concluded)
        .ok_or_else(Problem::missing)?;
    check_revision(s.revision, c.expected_revision)?;
    let scope = Scope {
        campaign,
        actor: &actor,
        cmd: None,
    };
    if c.kind == "creatureAttackMode" {
        return Ok(Json(
            typed_hit_feats::attack_mode::preview(&mut tx, &s.context(&scope), &s, c.payload)
                .await?,
        ));
    }
    Ok(Json(
        rules::preview(
            &mut tx,
            &s.context(&scope),
            &s.enc.participants,
            c.payload,
            s.revision,
        )
        .await?,
    ))
}
pub(super) async fn roll_result(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    link: (Uuid, Uuid, Uuid),
    total: Option<i32>,
    cmd: Uuid,
) -> Result<()> {
    initiative::answered(
        tx,
        &Scope {
            campaign,
            actor,
            cmd: Some(cmd),
        },
        link.0,
        link.1,
        link.2,
        total,
    )
    .await
}
pub(super) async fn close_session(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    account: Uuid,
) -> Result<()> {
    game::concentration::lock(tx, campaign).await?;
    if let Some(mut s) = load(tx, campaign, None, true).await?
        && s.session == session
    {
        let actor = game::enroll(tx, campaign, account, true).await?;
        let meta = game::CommandMeta {
            protocol_version: 1,
            command_id: Uuid::new_v4(),
        };
        game::reserve(
            tx,
            campaign,
            &actor,
            &meta,
            "combat.session.ended",
            &(session, s.enc.id),
        )
        .await?;
        let scope = Scope {
            campaign,
            actor: &actor,
            cmd: Some(meta.command_id),
        };
        let before = s.clone();
        commands::finish(tx, &scope, &mut s).await?;
        grapples::reconcile(tx, &scope, &mut s).await?;
        s.persist(tx).await?;
        scope.log(tx, &s, "combat.session.ended", json!({})).await?;
        projection::notify(tx, campaign, Some(&before), None).await?;
        game::complete(
            tx,
            campaign,
            &actor,
            &meta,
            &json!({"id":s.enc.id,"revision":s.revision}),
        )
        .await?;
    }
    Ok(())
}
