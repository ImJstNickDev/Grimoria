use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Profile {
    pub duration_minutes: u32,
    dismissal: Dismissal,
    ends_on: DeathRule,
    control: Controller,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reformation: Option<super::reformation::Profile>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Dismissal {
    Action,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum DeathRule {
    BearerOrCreatureDeath,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Controller {
    AttestedBearer,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Presence {
    pub elapsed_minutes: u32,
    pub appearance_visit: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance_encounter_id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DismissalInput {
    participant_id: Uuid,
    item_id: Uuid,
    item_revision: i32,
    call_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Elapsed {
    item_id: Uuid,
    call_id: Uuid,
    elapsed_minutes: u32,
}

fn active(binding: &Binding, id: Uuid) -> Result<&Call> {
    binding
        .call
        .as_ref()
        .filter(|call| {
            binding.attached
                && binding.pins.service.is_some()
                && call.id == id
                && call.state == State::Arrived
                && call.presence.is_some()
                && binding.absence.is_none()
        })
        .map(|call| &call.0)
        .ok_or_else(unavailable)
}

async fn finish(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    binding: &Binding,
    call: &mut Call,
    state: State,
    death_event: Option<Uuid>,
) -> Result<Value> {
    let row = required(s.enc.participant(binding.creature_id)?, "rowId")?;
    let cursor_anchor = s
        .enc
        .rows
        .iter()
        .enumerate()
        .find(|(_, candidate)| {
            s.enc.current_row == Some(row) && candidate.id == row && candidate.members.len() == 1
        })
        .map(|(index, candidate)| (index, candidate.clone()));
    call.state = state;
    persist_call(tx, s, binding.item_id, call).await?;
    s.bound_creature_controllers.remove(&binding.creature_id);
    commands::remove_participant(tx, scope, s, binding.creature_id, false).await?;
    if let Some((index, mut row)) = cursor_anchor {
        // A forced departure preserves the place of the live cursor until it moves.
        row.members.clear();
        s.enc.rows.insert(index.min(s.enc.rows.len()), row);
    }
    let result = json!({
        "itemId":binding.item_id,"callId":call.id,"creatureId":binding.creature_id,
        "state":call.state,"presence":call.presence,"bearerDeathEventId":death_event
    });
    scope
        .log(tx, s, "combat.boundCreature.serviceEnded", result.clone())
        .await?;
    Ok(result)
}

pub(super) async fn dismiss(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    input: DismissalInput,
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
    if item.revision != input.item_revision || !matches_attestation(&item, &binding.pins) {
        return Err(unavailable());
    }
    let mut call = active(&binding, input.call_id)?.clone();
    let context = s.context(scope);
    let participant = s
        .enc
        .participants
        .iter_mut()
        .find(|row| uid(row, "id") == Some(binding.bearer_id))
        .ok_or_else(Problem::missing)?;
    let payment = rules::payment(
        tx,
        &context,
        participant,
        "action",
        None,
        true,
        rules::PaymentPurpose::Ability,
    )
    .await?;
    let mut result = finish(tx, scope, s, &binding, &mut call, State::Dismissed, None).await?;
    result["payment"] = payment;
    Ok(result)
}

pub(super) async fn elapse(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    input: Elapsed,
) -> Result<Value> {
    let binding = binding(tx, scope, s, input.item_id).await?;
    let duration = binding
        .pins
        .service
        .as_ref()
        .ok_or_else(unavailable)?
        .duration_minutes;
    let mut call = active(&binding, input.call_id)?.clone();
    let presence = call.presence.as_mut().ok_or_else(Problem::internal)?;
    if input.elapsed_minutes <= presence.elapsed_minutes {
        return Err(Problem::conflict(
            "Indica il tempo di gioco complessivo trascorso dalla comparsa.",
        ));
    }
    presence.elapsed_minutes = input.elapsed_minutes;
    if input.elapsed_minutes >= duration {
        return finish(tx, scope, s, &binding, &mut call, State::Expired, None).await;
    }
    persist_call(tx, s, binding.item_id, &call).await?;
    Ok(json!({
        "itemId":binding.item_id,"callId":call.id,
        "elapsedMinutes":input.elapsed_minutes,"remainingMinutes":duration-input.elapsed_minutes
    }))
}

pub(super) async fn on_death(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    dead_participant: Uuid,
    from_builder: Option<Uuid>,
) -> Result<bool> {
    let mut ended = false;
    for binding in bindings(tx, scope, s).await?.into_iter().filter(|binding| {
        binding.creature_id == dead_participant || binding.bearer_id == dead_participant
    }) {
        let Some(call) = binding.call.as_ref() else {
            continue;
        };
        let reason = if binding.creature_id == dead_participant {
            State::CreatureDead
        } else {
            State::BearerDead
        };
        if let Ok(presence) = active(&binding, call.id) {
            let mut presence = presence.clone();
            finish(tx, scope, s, &binding, &mut presence, reason, from_builder).await?;
            ended = true;
        } else if binding.bearer_id == dead_participant
            && matches!(call.state, State::Scheduled | State::AwaitingPlacement)
        {
            let mut call = call.0.clone();
            call.state = State::Unavailable;
            persist_call(tx, s, binding.item_id, &call).await?;
            scope
                .log(
                    tx,
                    s,
                    "combat.boundCreature.unavailable",
                    json!({
                        "itemId":binding.item_id,"callId":call.id,"bearerDeathEventId":from_builder
                    }),
                )
                .await?;
            ended = true;
        }
    }
    Ok(ended)
}

pub(super) async fn controllers(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    s: &Stored,
) -> Result<BTreeMap<Uuid, Uuid>> {
    let active_bindings: Vec<Binding> = sqlx::query_as(
        "SELECT item_id,creature_id,bearer_id,pins,attached,absence,call_state,life_state
         FROM grimoria.combat_bound_creature_calls WHERE campaign_id=$1 AND encounter_id=$2
           AND attached AND absence IS NULL AND call_state->>'state'='arrived'
           AND call_state->'presence' IS NOT NULL AND pins->'service' IS NOT NULL",
    )
    .bind(campaign)
    .bind(s.enc.id)
    .fetch_all(&mut **tx)
    .await?;
    let mut controllers = BTreeMap::new();
    for binding in active_bindings {
        let Some((_, character)) = bearer(s, binding.bearer_id) else {
            continue;
        };
        let Some(actor) = holder(tx, campaign, s, &binding).await? else {
            continue;
        };
        if s.enc.participant(binding.creature_id).is_err() {
            continue;
        }
        let scope = Scope {
            campaign,
            actor: &actor,
            cmd: None,
        };
        if visible_item_for_owner(tx, &scope, character, &binding)
            .await?
            .is_some_and(|item| matches_attestation(&item, &binding.pins))
        {
            controllers.insert(binding.creature_id, character);
        }
    }
    Ok(controllers)
}
