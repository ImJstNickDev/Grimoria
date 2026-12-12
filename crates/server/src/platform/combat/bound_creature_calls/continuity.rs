use super::*;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum NextTurn {
    Waiting,
    AttestedElapsed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Transfer {
    source_encounter_id: Uuid,
    item_id: Uuid,
    item_revision: i32,
    participant_id: Uuid,
    wearer_confirmed: bool,
    association_confirmed: bool,
    #[serde(default)]
    control_confirmed: bool,
    next_bearer_turn: Option<NextTurn>,
    elapsed_minutes: Option<u32>,
    placement: Option<Placement>,
}

pub(super) async fn has_custody(tx: &mut Tx<'_>, source: Uuid, creature: Uuid) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.combat_bound_creature_calls
         WHERE encounter_id=$1 AND creature_id=$2 AND in_custody AND live_item_id IS NOT NULL)",
    )
    .bind(source)
    .bind(creature)
    .fetch_one(&mut **tx)
    .await?)
}

pub(super) async fn transfer(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    target: &mut Stored,
    input: Transfer,
) -> Result<Value> {
    if !input.wearer_confirmed || !input.association_confirmed {
        return Err(Problem::bad(
            "Attesta di nuovo il portatore e l’associazione con la creatura.",
        ));
    }
    let source = load(tx, scope.campaign, Some(input.source_encounter_id), false)
        .await?
        .filter(|s| s.enc.phase == Phase::Concluded)
        .ok_or_else(Problem::missing)?;
    let previous = binding(tx, scope, &source, input.item_id).await?;
    if !previous.attached
        || target.enc.participant(previous.creature_id).is_ok()
        || previous.pins.service.is_some() != input.control_confirmed
    {
        return Err(unavailable());
    }
    let (bearer, character) = bearer(target, input.participant_id).ok_or_else(unavailable)?;
    let row = required(bearer, "rowId")?;
    let previous_owner: Option<Uuid> = sqlx::query_scalar(
        "SELECT character_id FROM grimoria.combat_character_participations
         WHERE encounter_id=$1 AND participant_id=$2",
    )
    .bind(source.enc.id)
    .bind(previous.bearer_id)
    .fetch_optional(&mut **tx)
    .await?;
    if previous_owner != Some(character) {
        return Err(Problem::conflict(
            "Il legame richiede lo stesso portatore già attestato.",
        ));
    }
    let item = inventory::owned(
        tx,
        scope.campaign,
        character,
        input.item_id,
        input.item_revision,
    )
    .await?;
    let pins = item_pin(tx, &item).await?.ok_or_else(unavailable)?;
    if !matches_attestation(&item, &pins)
        || previous.pins.item != pins.item
        || previous.pins.item_release != pins.item_release
        || previous.pins.range_feet != pins.range_feet
        || previous.pins.service != pins.service
        || json!(previous.pins.creature) != json!(pins.creature)
    {
        return Err(unavailable());
    }
    let mut creature = source
        .enc
        .participant(previous.creature_id)
        .ok()
        .or(previous.absence.as_ref())
        .cloned()
        .ok_or_else(Problem::missing)?;
    if uid(&creature, "id") != Some(previous.creature_id)
        || creature["reference"] != json!(pins.creature)
        || uid(&creature, "summonId").is_some()
    {
        return Err(unavailable());
    }
    crate::platform::catalog::provenance::ensure_snapshot(tx, scope.campaign, &creature).await?;

    let mut call = previous.call.as_ref().map(|call| call.0.clone());
    let mut present = false;
    if let Some(call) = &mut call {
        call.requested_encounter_id.get_or_insert(source.enc.id);
        if matches!(call.state, State::Scheduled | State::AwaitingPlacement) {
            call.item_revision = item.revision;
        }
        if call.arrival_visit.is_some() {
            call.arrival_encounter_id.get_or_insert(source.enc.id);
        }
        match call.state {
            State::Scheduled => {
                if input.elapsed_minutes.is_some() || input.placement.is_some() {
                    return Err(Problem::bad(
                        "Verifica prima se il turno del portatore è trascorso.",
                    ));
                }
                let original_epoch = source
                    .enc
                    .participant(previous.bearer_id)
                    .ok()
                    .and_then(|member| uid(member, "epoch"));
                if original_epoch.is_none() || original_epoch != uid(bearer, "epoch") {
                    return Err(unavailable());
                }
                call.placement = None;
                match input.next_bearer_turn.ok_or_else(|| {
                    Problem::bad("Indica se il turno successivo del portatore è già trascorso.")
                })? {
                    NextTurn::Waiting => {
                        let began: bool = sqlx::query_scalar(
                            "SELECT EXISTS(SELECT FROM grimoria.combat_boundaries
                             WHERE encounter_id=$1 AND member_id=$2 AND boundary='start')",
                        )
                        .bind(target.enc.id)
                        .bind(input.participant_id)
                        .fetch_one(&mut **tx)
                        .await?;
                        if began {
                            return Err(Problem::conflict(
                                "Nell’incontro il portatore ha già iniziato un turno.",
                            ));
                        }
                        call.trigger_after_visit = Some(target.enc.frontier);
                    }
                    NextTurn::AttestedElapsed => {
                        call.state = State::AwaitingPlacement;
                        call.boundary_attestation = scope.cmd;
                    }
                }
            }
            State::Arrived if previous.absence.is_none() => {
                if input.next_bearer_turn.is_some() {
                    return Err(Problem::bad(
                        "La creatura ha già concluso l’attesa del richiamo.",
                    ));
                }
                if let Some(presence) = &mut call.presence {
                    let profile = pins.service.as_ref().ok_or_else(Problem::internal)?;
                    let elapsed = input
                        .elapsed_minutes
                        .filter(|elapsed| *elapsed >= presence.elapsed_minutes)
                        .ok_or_else(|| {
                            Problem::bad("Attesta i minuti di gioco dalla comparsa originaria.")
                        })?;
                    presence.elapsed_minutes = elapsed;
                    presence
                        .appearance_encounter_id
                        .get_or_insert(source.enc.id);
                    if elapsed >= profile.duration_minutes {
                        call.state = State::Expired;
                    }
                } else if input.elapsed_minutes.is_some() {
                    return Err(unavailable());
                }
                if call.state == State::Arrived {
                    let placement = input.placement.ok_or_else(|| {
                        Problem::bad("Indica la collocazione della creatura nel nuovo incontro.")
                    })?;
                    placement.check(pins.range_feet)?;
                    if target.enc.participants.len() >= 150 {
                        return Err(Problem::bad("Limite di 150 partecipanti raggiunto."));
                    }
                    if !living_creature(&creature, &pins) {
                        return Err(unavailable());
                    }
                    present = true;
                    call.placement = Some(placement);
                } else if input.placement.is_some() {
                    return Err(Problem::bad(
                        "La durata attestata ha già concluso il servizio.",
                    ));
                }
            }
            _ => {
                if input.next_bearer_turn.is_some()
                    || input.elapsed_minutes.is_some()
                    || input.placement.is_some()
                {
                    return Err(Problem::bad(
                        "Trasferisci il legame con la creatura assente.",
                    ));
                }
                if call.state == State::AwaitingPlacement {
                    call.placement = None;
                }
            }
        }
    } else if input.next_bearer_turn.is_some()
        || input.elapsed_minutes.is_some()
        || input.placement.is_some()
    {
        return Err(Problem::bad(
            "Il legame non ha ancora una richiesta di richiamo.",
        ));
    }

    library::reset_returning_creature(&mut creature, row, None)?;
    creature_focus::reconcile_return(tx, &mut creature, scope.campaign, target.enc.id).await?;
    let active = Binding {
        item_id: item.id,
        creature_id: previous.creature_id,
        bearer_id: input.participant_id,
        pins: DbJson(pins),
        attached: true,
        absence: (!present).then(|| creature.clone()),
        call: call.map(DbJson),
        life_state: previous
            .life_state
            .as_ref()
            .map(|episode| DbJson(episode.0.clone())),
    };
    if visible_item(tx, scope, target, &active).await?.is_none() {
        return Err(unavailable());
    }
    library::claim_creature_return(tx, source.enc.id, active.creature_id, target.enc.id).await?;
    let binding_id: Uuid = sqlx::query_scalar(
        "UPDATE grimoria.combat_bound_creature_calls SET in_custody=false
         WHERE encounter_id=$1 AND item_id=$2 RETURNING binding_id",
    )
    .bind(source.enc.id)
    .bind(item.id)
    .fetch_one(&mut **tx)
    .await?;
    let inserted = sqlx::query(
        "INSERT INTO grimoria.combat_bound_creature_calls
          (encounter_id,campaign_id,item_id,live_item_id,creature_id,bearer_id,pins,absence,call_state,binding_id,
           previous_encounter_id,life_state)
         VALUES($1,$2,$3,$3,$4,$5,$6,$7,$8,$9,$10,$11) ON CONFLICT DO NOTHING",
    )
    .bind(target.enc.id).bind(scope.campaign).bind(item.id).bind(active.creature_id).bind(active.bearer_id)
    .bind(DbJson(&active.pins.0))
    .bind(&active.absence)
    .bind(active.call.as_ref().map(|call| DbJson(&call.0)))
    .bind(binding_id).bind(source.enc.id)
    .bind(active.life_state.as_ref().map(|episode| DbJson(&episode.0)))
    .execute(&mut **tx).await?.rows_affected();
    if inserted != 1 {
        return Err(Problem::conflict(
            "L’esemplare o la creatura ha già un legame attivo.",
        ));
    }
    if present {
        target.enc.row_mut(row)?.members.push(active.creature_id);
        target.enc.participants.push(creature);
        spell_effects::reconcile(tx, scope.campaign, target).await?;
    } else {
        sqlx::query(
            "INSERT INTO grimoria.combat_creature_suspensions(encounter_id,participant_id,state)
             VALUES($1,$2,$3)",
        )
        .bind(target.enc.id)
        .bind(active.creature_id)
        .bind(&active.absence)
        .execute(&mut **tx)
        .await?;
    }
    notify_bearer(tx, scope, target, &active).await?;
    Ok(json!({
        "bindingId":binding_id,"itemId":input.item_id,"creatureId":active.creature_id,
        "sourceEncounterId":source.enc.id,"present":present,
        "callId":active.call.as_ref().map(|call| call.id),
        "callState":active.call.as_ref().map(|call| call.state),
        "previousItemRevision":previous.pins.item_revision,"itemRevision":item.revision,
        "nextBearerTurn":input.next_bearer_turn,"elapsedMinutes":input.elapsed_minutes
    }))
}

#[derive(sqlx::FromRow)]
struct Candidate {
    source_encounter_id: Uuid,
    source_title: String,
    creature_name: String,
    item_id: Uuid,
    character_id: Uuid,
    pins: DbJson<Pins>,
    call_state: Option<DbJson<Call>>,
    absent: bool,
}

pub(super) async fn candidates(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    target: &Stored,
) -> Result<Vec<Value>> {
    let bearers: Vec<_> = target
        .enc
        .participants
        .iter()
        .filter_map(|row| {
            let id = uid(row, "id")?;
            let (_, character) = bearer(target, id)?;
            Some((character, id))
        })
        .collect();
    if bearers.is_empty() {
        return Ok(Vec::new());
    }
    let characters: Vec<_> = bearers.iter().map(|(character, _)| *character).collect();
    let rows: Vec<Candidate> = sqlx::query_as(
        "SELECT b.encounter_id AS source_encounter_id,e.state->>'title' AS source_title,
                COALESCE(b.absence->>'name',
                    (SELECT p->>'name' FROM jsonb_array_elements(e.state->'participants') AS p
                      WHERE p->>'id'=b.creature_id::text), 'Creatura legata') AS creature_name,
                b.item_id, i.character_id,b.pins,b.call_state,(b.absence IS NOT NULL) AS absent
         FROM grimoria.combat_bound_creature_calls b
         JOIN grimoria.combat_encounters e ON e.id=b.encounter_id
         JOIN grimoria.inventory_items i ON (i.campaign_id,i.id)=(b.campaign_id,b.live_item_id)
         JOIN grimoria.combat_character_participations holder
           ON (holder.encounter_id,holder.participant_id,holder.character_id)
            =(b.encounter_id,b.bearer_id,i.character_id)
         WHERE b.campaign_id=$1 AND e.ended_at IS NOT NULL AND i.character_id=ANY($2)
           AND b.attached AND i.quantity=1
           AND NOT EXISTS (SELECT FROM grimoria.combat_creature_returns r
                            WHERE (r.source_encounter_id,r.participant_id)=(b.encounter_id,b.creature_id))
           AND NOT EXISTS (SELECT FROM grimoria.combat_bound_creature_calls other
                            WHERE other.campaign_id=b.campaign_id AND other.encounter_id<>b.encounter_id
                              AND other.in_custody AND other.live_item_id IS NOT NULL
                              AND (other.item_id=b.item_id OR other.creature_id=b.creature_id))
         ORDER BY e.ended_at DESC,b.item_id",
    )
    .bind(scope.campaign).bind(&characters).fetch_all(&mut **tx).await?;
    let mut result = Vec::new();
    for row in rows {
        let Some((_, participant)) = bearers
            .iter()
            .find(|(character, _)| *character == row.character_id)
        else {
            continue;
        };
        let item = inventory::items(tx, scope.campaign, row.character_id)
            .await?
            .into_iter()
            .find(|item| item.id == row.item_id);
        let Some(item) = item.filter(|item| {
            matches_source(item, &row.pins)
                && (!equipment::attunement_required(&item.definition)
                    || item.runtime["attuned"] == true)
        }) else {
            continue;
        };
        let item_view = inventory::view_item(tx, scope.campaign, scope.actor, &item).await?;
        let call = row.call_state.as_ref();
        let state = match call.map(|call| call.state) {
            Some(State::Scheduled) => "scheduled",
            Some(State::AwaitingPlacement) => "awaitingPlacement",
            Some(State::Arrived) if !row.absent => "arrived",
            _ => "absent",
        };
        let service = if state == "arrived" {
            call.and_then(|call| call.presence.as_ref()).zip(row.pins.service.as_ref()).map(
                |(presence, profile)| json!({
                    "elapsedMinutes":presence.elapsed_minutes,"durationMinutes":profile.duration_minutes,
                }),
            )
        } else {
            None
        };
        result.push(json!({
            "sourceEncounterId":row.source_encounter_id,"sourceTitle":row.source_title,
            "creatureName":row.creature_name,"itemId":row.item_id,"itemName":item_view["name"],
            "itemRevision":item.revision,"participantId":participant,"state":state,
            "rangeFeet":row.pins.range_feet,"requiresControlConfirmation":row.pins.service.is_some(),
            "service":service,
        }));
    }
    Ok(result)
}
