//! An acquired item calls one already recorded participant. An absence is not a despawn.
mod continuity;
mod reformation;
mod service;

use super::{model::*, *};
use crate::platform::builder::storage::combat_runtime;
use game::{
    equipment,
    inventory::{self, Item},
};
use grimoria_compendium::builder::EntryRef;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Pins {
    item: EntryRef,
    item_release: Uuid,
    item_revision: i32,
    creature: Reference,
    range_feet: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    service: Option<service::Profile>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum State {
    Scheduled,
    AwaitingPlacement,
    Arrived,
    Unavailable,
    Detached,
    Dismissed,
    Expired,
    CreatureDead,
    BearerDead,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Call {
    id: Uuid,
    state: State,
    item_revision: i32,
    requested_visit: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    requested_encounter_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trigger_after_visit: Option<i32>,
    arrival_visit: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arrival_encounter_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    boundary_attestation: Option<Uuid>,
    placement: Option<Placement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    presence: Option<service::Presence>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Placement {
    position: String,
    distance_feet: u16,
    unoccupied: bool,
}

impl Placement {
    fn check(&self, range: u16) -> Result<()> {
        if self.position.trim().is_empty()
            || self.position.chars().count() > 200
            || self.distance_feet > range
            || !self.unoccupied
        {
            return Err(Problem::bad(
                "Indica uno spazio libero entro la portata del richiamo.",
            ));
        }
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
struct Binding {
    item_id: Uuid,
    creature_id: Uuid,
    bearer_id: Uuid,
    pins: DbJson<Pins>,
    attached: bool,
    absence: Option<Value>,
    #[sqlx(rename = "call_state")]
    call: Option<DbJson<Call>>,
    life_state: Option<DbJson<reformation::Episode>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Bind {
    participant_id: Uuid,
    creature_id: Uuid,
    item_id: Uuid,
    item_revision: i32,
    wearer_confirmed: bool,
    association_confirmed: bool,
    #[serde(default)]
    control_confirmed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    participant_id: Uuid,
    item_id: Uuid,
    item_revision: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Locate {
    item_id: Uuid,
    call_id: Uuid,
    placement: Placement,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Detach {
    item_id: Uuid,
}

fn unavailable() -> Problem {
    Problem::conflict("L’esemplare o la creatura legata è indisponibile.")
}

async fn bindings(tx: &mut Tx<'_>, scope: &Scope<'_>, s: &Stored) -> Result<Vec<Binding>> {
    Ok(sqlx::query_as(
        "SELECT item_id,creature_id,bearer_id,pins,attached,absence,call_state,life_state
         FROM grimoria.combat_bound_creature_calls WHERE campaign_id=$1 AND encounter_id=$2
         ORDER BY item_id",
    )
    .bind(scope.campaign)
    .bind(s.enc.id)
    .fetch_all(&mut **tx)
    .await?)
}

async fn binding(tx: &mut Tx<'_>, scope: &Scope<'_>, s: &Stored, item: Uuid) -> Result<Binding> {
    Ok(sqlx::query_as(
        "SELECT item_id,creature_id,bearer_id,pins,attached,absence,call_state,life_state
         FROM grimoria.combat_bound_creature_calls
         WHERE campaign_id=$1 AND encounter_id=$2 AND item_id=$3",
    )
    .bind(scope.campaign)
    .bind(s.enc.id)
    .bind(item)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(Problem::missing)?)
}

async fn persist_call(tx: &mut Tx<'_>, s: &Stored, item: Uuid, call: &Call) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.combat_bound_creature_calls SET call_state=$3 WHERE encounter_id=$1 AND item_id=$2",
    )
    .bind(s.enc.id).bind(item).bind(DbJson(call)).execute(&mut **tx).await?;
    Ok(())
}

fn bearer(s: &Stored, id: Uuid) -> Option<(&Value, Uuid)> {
    let member = s.enc.participant(id).ok()?;
    if !suppression::present(member) || s.is_object(id) || member["dead"] == true {
        return None;
    }
    Some((member, uid(member, "characterId")?))
}

async fn item_pin(tx: &mut Tx<'_>, item: &Item) -> Result<Option<Pins>> {
    let Some(raw) = item.definition.pointer("/mechanics/data/boundCreatureCall") else {
        return Ok(None);
    };
    let item_reference: EntryRef = decode(item.definition["reference"].clone())?;
    let Some(item_release) = uid(&item.definition["mechanics"], "releaseId") else {
        return Ok(None);
    };
    let range_feet = decode(raw["rangeFeet"].clone())?;
    let service = raw.get("service").cloned().map(decode).transpose()?;
    let relation: Option<(Uuid, String, i32)> = sqlx::query_as(
        "SELECT creature.release_id,creature.entry_id,creature.revision
         FROM grimoria.catalog_relations l
         JOIN grimoria.catalog_releases r ON r.id=l.release_id
         JOIN grimoria.catalog_entries e ON (e.release_id,e.entry_id)=(l.release_id,l.entry_id)
         JOIN grimoria.catalog_entries creature
           ON (creature.release_id,creature.entry_id)=(l.target_release_id,l.target_entry_id)
         WHERE l.release_id=$1 AND l.entry_id=$2 AND l.kind='/boundCreatureCall/statBlock/target'
           AND r.pack_id=$3 AND r.version=$4 AND e.revision=$5 AND e.kind='magic-item'
           AND e.entry#>'{data,boundCreatureCall}'=$6 AND creature.kind='creature'",
    )
    .bind(item_release)
    .bind(&item_reference.entry_id)
    .bind(&item_reference.pack_id)
    .bind(&item_reference.pack_version)
    .bind(item_reference.revision)
    .bind(raw)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(relation.map(|(release_id, entry_id, revision)| Pins {
        item: item_reference,
        item_release,
        item_revision: item.revision,
        range_feet,
        service,
        creature: Reference {
            release_id,
            entry_id,
            revision,
        },
    }))
}

fn matches_source(item: &Item, pins: &Pins) -> bool {
    item.quantity == 1
        && uid(&item.definition["mechanics"], "releaseId") == Some(pins.item_release)
        && item.definition["reference"] == json!(pins.item)
}

fn matches_attestation(item: &Item, pins: &Pins) -> bool {
    matches_source(item, pins)
        && item.revision == pins.item_revision
        && (!equipment::attunement_required(&item.definition) || item.runtime["attuned"] == true)
}

fn living_creature(member: &Value, pins: &Pins) -> bool {
    matches!(member["kind"].as_str(), Some("ally" | "neutral" | "enemy"))
        && member["reference"] == json!(pins.creature)
        && uid(member, "summonId").is_none()
        && member["dead"] != true
        && member["life"] != "dead"
        && member["transformation"].is_null()
        && suppression::present(member)
}

fn available_creature(member: &Value, pins: &Pins) -> bool {
    living_creature(member, pins) && member["hp"].as_i64().is_some_and(|hp| hp > 0)
}

async fn holder(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    s: &Stored,
    binding: &Binding,
) -> Result<Option<game::GameActor>> {
    let Some((member, character)) = bearer(s, binding.bearer_id) else {
        return Ok(None);
    };
    let Some(account) = uid(member, "account") else {
        return Ok(None);
    };
    let current = projection::viewers(tx, campaign)
        .await?
        .into_iter()
        .any(|viewer| {
            viewer.character == character
                && viewer.account == account
                && Some(viewer.epoch) == uid(member, "epoch")
        });
    if !current {
        return Ok(None);
    }
    Ok(Some(game::enroll(tx, campaign, account, false).await?))
}

async fn visible_item(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    binding: &Binding,
) -> Result<Option<Item>> {
    let Some((_, character)) = bearer(s, binding.bearer_id) else {
        return Ok(None);
    };
    let Some(actor) = holder(tx, scope.campaign, s, binding).await? else {
        return Ok(None);
    };
    if !scope.actor.is_dm && scope.actor.account_id != actor.account_id {
        return Ok(None);
    }
    visible_item_for_owner(
        tx,
        &Scope {
            actor: &actor,
            ..*scope
        },
        character,
        binding,
    )
    .await
}

async fn visible_item_for_owner(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    character: Uuid,
    binding: &Binding,
) -> Result<Option<Item>> {
    let item = inventory::items(tx, scope.campaign, character)
        .await?
        .into_iter()
        .find(|item| item.id == binding.item_id);
    let Some(item) = item.filter(|item| matches_source(item, &binding.pins)) else {
        return Ok(None);
    };
    if !item_attack_replacement::item_available(tx, scope, &item).await? {
        return Ok(None);
    }
    Ok(Some(item))
}

async fn notify_bearer(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    binding: &Binding,
) -> Result<()> {
    if let Some(account) = s
        .enc
        .participant(binding.bearer_id)
        .ok()
        .and_then(|row| uid(row, "account"))
        && visible_item(tx, scope, s, binding).await?.is_some()
    {
        events::changed_for(tx, scope.campaign, account, "combat.changed").await?;
    }
    Ok(())
}

async fn bind(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    input: Bind,
    reattest: bool,
) -> Result<Value> {
    if !input.wearer_confirmed || !input.association_confirmed {
        return Err(Problem::bad(
            "Attesta il portatore e l’associazione con la creatura.",
        ));
    }
    let (_, character) = bearer(s, input.participant_id).ok_or_else(unavailable)?;
    let item = inventory::owned(
        tx,
        scope.campaign,
        character,
        input.item_id,
        input.item_revision,
    )
    .await?;
    let pins = item_pin(tx, &item).await?.ok_or_else(unavailable)?;
    if pins.service.is_some() != input.control_confirmed {
        return Err(Problem::bad(
            "Conferma l’autorità del portatore prevista per questo servizio.",
        ));
    }
    let existing = if reattest {
        Some(binding(tx, scope, s, input.item_id).await?)
    } else {
        None
    };
    let member = s
        .enc
        .participant(input.creature_id)
        .ok()
        .or(existing
            .as_ref()
            .and_then(|binding| binding.absence.as_ref()))
        .ok_or_else(Problem::missing)?;
    if !matches_attestation(&item, &pins)
        || !available_creature(member, &pins)
        || uid(member, "controller").is_some_and(|controller| controller != character)
    {
        return Err(unavailable());
    }
    if let Some(existing) = existing {
        if !existing.attached
            || existing.bearer_id != input.participant_id
            || existing.creature_id != input.creature_id
            || existing.pins.item != pins.item
            || existing.pins.item_release != pins.item_release
            || existing.pins.range_feet != pins.range_feet
            || existing.pins.service != pins.service
            || json!(existing.pins.creature) != json!(pins.creature)
        {
            return Err(unavailable());
        }
        if visible_item(tx, scope, s, &existing).await?.is_none() {
            return Err(unavailable());
        }
        let prior = existing.pins.item_revision;
        sqlx::query(
            "UPDATE grimoria.combat_bound_creature_calls SET pins=$3,
             call_state=CASE WHEN $4 AND call_state->>'state' IN ('scheduled','awaitingPlacement')
                             THEN jsonb_set(call_state,'{state}','\"unavailable\"') ELSE call_state END
             WHERE encounter_id=$1 AND item_id=$2",
        )
        .bind(s.enc.id)
        .bind(item.id)
        .bind(DbJson(&pins))
        .bind(prior != pins.item_revision)
        .execute(&mut **tx)
        .await?;
        notify_bearer(tx, scope, s, &existing).await?;
        return Ok(json!({
            "itemId":item.id,"creatureId":input.creature_id,"previousItemRevision":prior,"pins":pins
        }));
    }
    let inserted = sqlx::query(
        "INSERT INTO grimoria.combat_bound_creature_calls
         (encounter_id,campaign_id,item_id,live_item_id,creature_id,bearer_id,pins)
         VALUES($1,$2,$3,$3,$4,$5,$6) ON CONFLICT DO NOTHING",
    )
    .bind(s.enc.id)
    .bind(scope.campaign)
    .bind(item.id)
    .bind(input.creature_id)
    .bind(input.participant_id)
    .bind(DbJson(&pins))
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if inserted != 1 {
        return Err(Problem::conflict(
            "L’esemplare o la creatura ha già un’associazione.",
        ));
    }
    let active = binding(tx, scope, s, item.id).await?;
    notify_bearer(tx, scope, s, &active).await?;
    Ok(json!({"itemId":item.id,"creatureId":input.creature_id,"pins":pins}))
}

async fn request(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    input: Request,
) -> Result<Value> {
    if scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    let binding = binding(tx, scope, s, input.item_id).await?;
    if binding.bearer_id != input.participant_id {
        return Err(Problem::missing());
    }
    let item = visible_item(tx, scope, s, &binding)
        .await?
        .ok_or_else(Problem::missing)?;
    if !matches_attestation(&item, &binding.pins)
        || item.revision != input.item_revision
        || !binding.attached
        || binding
            .absence
            .as_ref()
            .is_none_or(|member| !available_creature(member, &binding.pins))
        || s.enc.participant(binding.creature_id).is_ok()
        || !s.enc.active_visit()
        || !s.is_acting(binding.bearer_id)
        || binding
            .call
            .as_ref()
            .is_some_and(|call| matches!(call.state, State::Scheduled | State::AwaitingPlacement))
    {
        return Err(unavailable());
    }
    let context = s.context(scope);
    let member = s
        .enc
        .participants
        .iter_mut()
        .find(|row| uid(row, "id") == Some(binding.bearer_id))
        .ok_or_else(unavailable)?;
    let payment = rules::payment(
        tx,
        &context,
        member,
        "action",
        None,
        true,
        rules::PaymentPurpose::Ability,
    )
    .await?;
    let call = Call {
        id: scope.cmd.ok_or_else(Problem::internal)?,
        state: State::Scheduled,
        item_revision: input.item_revision,
        requested_visit: s.enc.frontier,
        requested_encounter_id: Some(s.enc.id),
        trigger_after_visit: None,
        arrival_visit: None,
        arrival_encounter_id: None,
        boundary_attestation: None,
        placement: None,
        presence: None,
    };
    persist_call(tx, s, binding.item_id, &call).await?;
    Ok(
        json!({"itemId":input.item_id,"callId":call.id,"requestedVisit":call.requested_visit,"payment":payment}),
    )
}

async fn arrival(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    binding: &Binding,
    call: &mut Call,
) -> Result<bool> {
    let Some(member) = binding
        .absence
        .as_ref()
        .filter(|member| available_creature(member, &binding.pins))
    else {
        call.state = State::Unavailable;
        return Ok(false);
    };
    let bearer_available = if let Some((_, character)) = bearer(s, binding.bearer_id) {
        combat_runtime(tx, scope.campaign, scope.actor, character, false)
            .await?
            .is_some_and(|sheet| {
                sheet.playable
                    && sheet
                        .state
                        .pointer("/hitPoints/current")
                        .and_then(Value::as_u64)
                        .is_none_or(|hp| hp > 0)
            })
    } else {
        false
    };
    if !binding.attached
        || !bearer_available
        || s.enc.participant(binding.creature_id).is_ok()
        || visible_item(tx, scope, s, binding)
            .await?
            .is_none_or(|item| {
                !matches_attestation(&item, &binding.pins) || item.revision != call.item_revision
            })
    {
        call.state = State::Unavailable;
        return Ok(false);
    }
    let Some(placement) = &call.placement else {
        call.state = State::AwaitingPlacement;
        return Ok(false);
    };
    if s.enc.participants.len() >= 150 {
        call.state = State::AwaitingPlacement;
        return Ok(false);
    }
    let row = required(s.enc.participant(binding.bearer_id)?, "rowId")?;
    let mut member = member.clone();
    crate::platform::catalog::provenance::ensure_snapshot(tx, scope.campaign, &member).await?;
    creature_focus::reconcile_return(tx, &mut member, scope.campaign, s.enc.id).await?;
    member["rowId"] = json!(row);
    member["kind"] = json!("ally");
    s.enc.row_mut(row)?.members.push(binding.creature_id);
    s.enc.participants.push(member);
    sqlx::query(
        "UPDATE grimoria.combat_bound_creature_calls SET absence=NULL WHERE encounter_id=$1 AND item_id=$2",
    )
    .bind(s.enc.id).bind(binding.item_id).execute(&mut **tx).await?;
    sqlx::query(
        "DELETE FROM grimoria.combat_creature_suspensions WHERE encounter_id=$1 AND participant_id=$2",
    )
    .bind(s.enc.id).bind(binding.creature_id).execute(&mut **tx).await?;
    call.state = State::Arrived;
    call.presence = binding.pins.service.as_ref().map(|_| service::Presence {
        elapsed_minutes: 0,
        appearance_visit: s.enc.frontier,
        appearance_encounter_id: Some(s.enc.id),
    });
    if call.presence.is_some()
        && let Some((_, character)) = bearer(s, binding.bearer_id)
    {
        s.bound_creature_controllers
            .insert(binding.creature_id, character);
    }
    scope.log(tx, s, "combat.boundCreature.arrived", json!({
        "itemId":binding.item_id,"participantId":binding.creature_id,"callId":call.id,
        "arrivalVisit":call.arrival_visit,"resolvedVisit":s.enc.frontier,"placement":placement
    })).await?;
    Ok(true)
}

async fn locate(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    input: Locate,
) -> Result<Value> {
    let binding = binding(tx, scope, s, input.item_id).await?;
    input.placement.check(binding.pins.range_feet)?;
    let call = binding
        .call
        .as_ref()
        .filter(|call| call.id == input.call_id)
        .map(|call| &call.0)
        .ok_or_else(unavailable)?;
    if !matches!(call.state, State::Scheduled | State::AwaitingPlacement) {
        return Err(unavailable());
    }
    // A placement may be attested before the boundary. Resolving a late
    // placement does not reopen a historical turn.
    let mut update = call.clone();
    update.placement = Some(input.placement);
    let active_join = update.state == State::AwaitingPlacement
        && arrival(tx, scope, s, &binding, &mut update).await?
        && update.arrival_visit == Some(s.enc.frontier)
        && update
            .arrival_encounter_id
            .is_none_or(|encounter| encounter == s.enc.id)
        && s.enc.active_visit();
    persist_call(tx, s, binding.item_id, &update).await?;
    if active_join {
        turns::join_current(tx, scope, s, binding.bearer_id, binding.creature_id).await?;
    }
    if update.state != call.state {
        notify_bearer(tx, scope, s, &binding).await?;
    }
    Ok(json!({"itemId":input.item_id,"callId":update.id,"state":update.state}))
}

async fn detach(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    input: Detach,
) -> Result<Value> {
    let binding = binding(tx, scope, s, input.item_id).await?;
    if !binding.attached {
        return Err(unavailable());
    }
    sqlx::query(
        "UPDATE grimoria.combat_bound_creature_calls SET attached=false, in_custody=false,
          call_state=CASE WHEN call_state->>'state' IN ('scheduled','awaitingPlacement','arrived')
                    THEN jsonb_set(call_state,'{state}','\"detached\"') ELSE call_state END
         WHERE encounter_id=$1 AND item_id=$2",
    )
    .bind(s.enc.id)
    .bind(binding.item_id)
    .execute(&mut **tx)
    .await?;
    if s.bound_creature_controllers
        .remove(&binding.creature_id)
        .is_some()
        && s.enc
            .participant(binding.creature_id)
            .is_ok_and(|member| uid(member, "controller").is_none())
    {
        creature_focus::retire_checks(tx, scope.campaign, s.enc.id, binding.creature_id, None)
            .await?;
    }
    if binding
        .absence
        .as_ref()
        .is_some_and(|row| available_creature(row, &binding.pins))
        || binding.call.as_ref().is_some_and(|call| {
            matches!(
                call.state,
                State::Scheduled | State::AwaitingPlacement | State::Arrived
            )
        })
    {
        notify_bearer(tx, scope, s, &binding).await?;
    }
    Ok(json!({"itemId":input.item_id}))
}

pub(super) async fn command(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    kind: &str,
    input: &Value,
) -> Result<Value> {
    if kind == "scheduleBoundCreatureCall" {
        return request(tx, scope, s, decode(input.clone())?).await;
    }
    if kind == "dismissBoundCreatureCall" {
        return service::dismiss(tx, scope, s, decode(input.clone())?).await;
    }
    if !scope.actor.is_dm {
        return Err(Problem::forbidden());
    }
    match kind {
        "attestBoundCreatureReformation" => {
            reformation::attest(tx, scope, s, decode(input.clone())?).await
        }
        "attestBoundCreatureElapsedTime" => {
            service::elapse(tx, scope, s, decode(input.clone())?).await
        }
        "transferBoundCreatureCall" => {
            continuity::transfer(tx, scope, s, decode(input.clone())?).await
        }
        "bindCreatureCall" | "reattestCreatureCall" => {
            bind(
                tx,
                scope,
                s,
                decode(input.clone())?,
                kind == "reattestCreatureCall",
            )
            .await
        }
        "placeBoundCreatureCall" => locate(tx, scope, s, decode(input.clone())?).await,
        "detachBoundCreatureCall" => detach(tx, scope, s, decode(input.clone())?).await,
        _ => Err(Problem::bad("Richiamo sconosciuto.")),
    }
}

pub(super) async fn record_absence(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    participant: Uuid,
    despawn: bool,
) -> Result<()> {
    let row = s.enc.participant(participant)?;
    let change: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE grimoria.combat_bound_creature_calls SET
              absence=CASE WHEN creature_id=$2 THEN $3 ELSE absence END,
              attached=attached AND NOT ($4 AND creature_id=$2),
              in_custody=in_custody AND NOT ($4 AND creature_id=$2),
              call_state=CASE WHEN (bearer_id=$2 AND call_state->>'state' IN ('scheduled','awaitingPlacement'))
                        OR (creature_id=$2 AND call_state->>'state'='arrived' AND call_state->'presence' IS NOT NULL)
                        THEN jsonb_set(call_state,'{state}','\"unavailable\"') ELSE call_state END
         WHERE encounter_id=$1 AND (creature_id=$2 OR bearer_id=$2) RETURNING item_id",
    )
    .bind(s.enc.id).bind(participant)
    .bind((!despawn).then_some(row)).bind(despawn)
    .fetch_all(&mut **tx).await?;
    if !despawn && !change.is_empty() {
        sqlx::query(
            "INSERT INTO grimoria.combat_creature_suspensions(encounter_id,participant_id,state)
             SELECT encounter_id,creature_id,absence FROM grimoria.combat_bound_creature_calls
             WHERE encounter_id=$1 AND creature_id=$2 AND absence IS NOT NULL
             ON CONFLICT (encounter_id,participant_id) DO UPDATE SET state=EXCLUDED.state",
        )
        .bind(s.enc.id)
        .bind(participant)
        .execute(&mut **tx)
        .await?;
    }
    for item in change {
        let current = binding(tx, scope, s, item).await?;
        notify_bearer(tx, scope, s, &current).await?;
    }
    Ok(())
}

pub(super) async fn controllers(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    s: &Stored,
) -> Result<std::collections::BTreeMap<Uuid, Uuid>> {
    service::controllers(tx, campaign, s).await
}

pub(super) async fn on_death(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    participant: Uuid,
    event: Option<Uuid>,
) -> Result<bool> {
    service::on_death(tx, scope, s, participant, event).await
}

pub(super) async fn observe_creature_life(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    participant: Uuid,
    dead: bool,
) -> Result<()> {
    reformation::observe(tx, scope, s, participant, dead).await
}

pub(super) async fn regrouping_with_bearer(
    tx: &mut Tx<'_>,
    s: &Stored,
    moving: Uuid,
) -> Result<Vec<Uuid>> {
    let pairs: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT creature_id,bearer_id FROM grimoria.combat_bound_creature_calls
         WHERE encounter_id=$1 AND attached AND absence IS NULL AND call_state->>'state'='arrived'
           AND (creature_id=$2 OR bearer_id=$2)",
    )
    .bind(s.enc.id)
    .bind(moving)
    .fetch_all(&mut **tx)
    .await?;
    let mut followers = Vec::new();
    for (creature, bearer) in pairs {
        if creature == moving && s.enc.participant(bearer).is_ok() {
            return Err(Problem::conflict(
                "La creatura condivide l’iniziativa del portatore.",
            ));
        }
        if bearer == moving && s.enc.participant(creature).is_ok() {
            followers.push(creature);
        }
    }
    Ok(followers)
}

pub(super) async fn has_custody(tx: &mut Tx<'_>, source: Uuid, creature: Uuid) -> Result<bool> {
    continuity::has_custody(tx, source, creature).await
}

pub(super) async fn on_start(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    row: Uuid,
) -> Result<()> {
    let pending: Vec<_> = bindings(tx, scope, s)
        .await?
        .into_iter()
        .filter(|binding| {
            binding.attached
                && binding.call.as_ref().is_some_and(|call| {
                    call.state == State::Scheduled
                        && call.trigger_after_visit.unwrap_or(call.requested_visit) < s.enc.frontier
                })
        })
        .collect();
    if pending.is_empty() {
        return Ok(());
    }
    let bearers: Vec<Uuid> = sqlx::query_scalar(
        "SELECT m FROM unnest($3::uuid[]) m WHERE NOT EXISTS (
            SELECT FROM grimoria.combat_boundaries WHERE encounter_id=$1 AND cycle=$2 AND member_id=m AND boundary='start'
        )",
    )
    .bind(s.enc.id).bind(s.enc.cycle).bind(&s.enc.row_mut(row)?.members)
    .fetch_all(&mut **tx).await?;
    for mut binding in pending
        .into_iter()
        .filter(|binding| bearers.contains(&binding.bearer_id))
    {
        let mut call = binding.call.take().ok_or_else(Problem::internal)?.0;
        call.arrival_visit = Some(s.enc.frontier);
        call.arrival_encounter_id = Some(s.enc.id);
        arrival(tx, scope, s, &binding, &mut call).await?;
        persist_call(tx, s, binding.item_id, &call).await?;
        scope.log(tx, s, "combat.boundCreature.boundary", json!({
            "itemId":binding.item_id,"callId":call.id,"arrivalVisit":call.arrival_visit,"state":call.state
        })).await?;
        notify_bearer(tx, scope, s, &binding).await?;
    }
    Ok(())
}

pub(super) async fn projection(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &Stored,
    viewer: Option<&projection::Viewer>,
) -> Result<Value> {
    let existing = bindings(tx, scope, s).await?;
    let mut calls = Vec::new();
    for binding in &existing {
        let item = match viewer {
            Some(viewer)
                if bearer(s, binding.bearer_id).is_some_and(|(member, character)| {
                    character == viewer.character && uid(member, "epoch") == Some(viewer.epoch)
                }) =>
            {
                visible_item(tx, scope, s, binding).await?
            }
            Some(_) => continue,
            None => {
                if let Some((_, character)) = bearer(s, binding.bearer_id) {
                    inventory::items(tx, scope.campaign, character)
                        .await?
                        .into_iter()
                        .find(|item| item.id == binding.item_id)
                } else {
                    None
                }
            }
        };
        if viewer.is_some() && item.is_none() {
            continue;
        }
        let state = match &binding.call {
            Some(call) if matches!(call.state, State::Scheduled | State::AwaitingPlacement) => {
                json!(call.state)
            }
            _ if !binding.attached => json!("detached"),
            _ if binding.absence.is_some() => {
                if binding
                    .absence
                    .as_ref()
                    .is_some_and(|row| available_creature(row, &binding.pins))
                {
                    json!("absent")
                } else {
                    json!("unavailable")
                }
            }
            Some(call) => json!(call.state),
            _ => json!("bound"),
        };
        let item_view = if let Some(item) = &item {
            inventory::view_item(tx, scope.campaign, scope.actor, item).await?
        } else {
            json!({"name":"Esemplare indisponibile"})
        };
        let mut view = json!({
            "itemId":binding.item_id,"itemRevision":item.as_ref().map(|item| item.revision),
            "itemName":item_view["name"],"participantId":binding.bearer_id,"state":state,
            "callId":binding.call.as_ref().map(|call| call.id),
        });
        if viewer.is_none() {
            if let Some(reformation) = reformation::project(binding, s) {
                view["reformation"] = reformation;
            }
            view["arrivalVisit"] = json!(binding.call.as_ref().and_then(|call| call.arrival_visit));
            view["requestedEncounterId"] = json!(
                binding
                    .call
                    .as_ref()
                    .and_then(|call| call.requested_encounter_id)
            );
            view["arrivalEncounterId"] = json!(
                binding
                    .call
                    .as_ref()
                    .and_then(|call| call.arrival_encounter_id)
            );
            view["boundaryAttestation"] = json!(
                binding
                    .call
                    .as_ref()
                    .and_then(|call| call.boundary_attestation)
            );
            view["creatureId"] = json!(binding.creature_id);
            view["rangeFeet"] = json!(binding.pins.range_feet);
            view["creatureName"] = s
                .enc
                .participant(binding.creature_id)
                .ok()
                .or(binding.absence.as_ref())
                .map_or(Value::Null, |row| row["name"].clone());
            view["placement"] = json!(
                binding
                    .call
                    .as_ref()
                    .and_then(|call| call.placement.as_ref())
            );
            view["requiresControlConfirmation"] = json!(binding.pins.service.is_some());
            if let Some(profile) = &binding.pins.service
                && let Some(call) = binding.call.as_ref()
                && let Some(presence) = &call.presence
            {
                view["presence"] = json!({
                    "id":call.id,"state":call.state,"elapsedMinutes":presence.elapsed_minutes,
                    "durationMinutes":profile.duration_minutes,"appearanceVisit":presence.appearance_visit,
                    "appearanceEncounterId":presence.appearance_encounter_id,
                });
            }
            view["canReattest"] = json!(
                binding.attached
                    && item.as_ref().is_some_and(|item| {
                        matches_source(item, &binding.pins)
                            && item.revision != binding.pins.item_revision
                    })
                    && s.enc
                        .participant(binding.creature_id)
                        .ok()
                        .or(binding.absence.as_ref())
                        .is_some_and(|row| available_creature(row, &binding.pins))
            );
        } else {
            let current = item
                .as_ref()
                .is_some_and(|item| matches_attestation(item, &binding.pins));
            let ready = current && state == "absent";
            let receipt = current
                && matches!(
                    state.as_str(),
                    Some("scheduled" | "awaitingPlacement" | "arrived")
                );
            view["state"] = if receipt {
                state
            } else if ready {
                json!("ready")
            } else {
                json!("unavailable")
            };
            if receipt
                && s.enc.active_visit()
                && s.is_acting(binding.bearer_id)
                && binding
                    .call
                    .as_ref()
                    .is_some_and(|call| call.state == State::Arrived && call.presence.is_some())
            {
                view["canDismiss"] = json!(true);
            }
            if !receipt {
                view.as_object_mut()
                    .ok_or_else(Problem::internal)?
                    .remove("callId");
            }
            view["canSchedule"] =
                json!(ready && s.enc.active_visit() && s.is_acting(binding.bearer_id));
        }
        calls.push(view);
    }
    let mut candidates = Vec::new();
    if viewer.is_none() {
        let inventory: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT character_id,id FROM grimoria.inventory_items i
             WHERE campaign_id=$1 AND character_id=ANY($2) AND quantity=1
               AND definition#>'{mechanics,data,boundCreatureCall}' IS NOT NULL
               AND NOT EXISTS (SELECT FROM grimoria.combat_bound_creature_calls b
                                WHERE b.campaign_id=i.campaign_id AND b.item_id=i.id
                                  AND b.in_custody AND b.live_item_id IS NOT NULL)
             ORDER BY acquired_at,id",
        )
        .bind(scope.campaign)
        .bind(
            s.enc
                .participants
                .iter()
                .filter_map(|row| uid(row, "characterId"))
                .collect::<Vec<_>>(),
        )
        .fetch_all(&mut **tx)
        .await?;
        for (character, item_id) in inventory {
            if existing.iter().any(|binding| binding.item_id == item_id) {
                continue;
            }
            let Some(bearer) = s
                .enc
                .participants
                .iter()
                .find(|row| uid(row, "characterId") == Some(character))
            else {
                continue;
            };
            let Some(item) = inventory::items(tx, scope.campaign, character)
                .await?
                .into_iter()
                .find(|item| item.id == item_id)
            else {
                continue;
            };
            if let Some(pins) = item_pin(tx, &item).await?
                && matches_attestation(&item, &pins)
            {
                let creatures: Vec<_> = s
                    .enc
                    .participants
                    .iter()
                    .filter(|row| {
                        available_creature(row, &pins)
                            && uid(row, "controller")
                                .is_none_or(|controller| controller == character)
                            && !existing
                                .iter()
                                .any(|binding| uid(row, "id") == Some(binding.creature_id))
                    })
                    .map(|row| json!({"id":row["id"],"name":row["name"]}))
                    .collect();
                if !creatures.is_empty() {
                    let item_view =
                        inventory::view_item(tx, scope.campaign, scope.actor, &item).await?;
                    candidates.push(json!({
                        "itemId":item.id,"itemRevision":item.revision,"itemName":item_view["name"],
                        "participantId":bearer["id"],"bearerName":bearer["name"],"creatures":creatures,"requiresControlConfirmation":pins.service.is_some()
                    }));
                }
            }
        }
    }
    let mut result = json!({"calls":calls,"candidates":candidates});
    if viewer.is_none() {
        result["transfers"] = json!(continuity::candidates(tx, scope, s).await?);
    }
    Ok(result)
}
