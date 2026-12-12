use super::{model::*, *};

async fn boundary(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    row: Uuid,
    edge: rules::Boundary,
) -> Result<()> {
    let ids = match edge {
        rules::Boundary::Start => s
            .enc
            .rows
            .iter()
            .find(|r| r.id == row)
            .map(|r| r.members.clone())
            .unwrap_or_default(),
        rules::Boundary::End => s
            .enc
            .turn_members
            .iter()
            .copied()
            .filter(|id| s.enc.is_boundary_member(*id) && s.enc.participant(*id).is_ok())
            .collect(),
    };
    boundary_members(tx, scope, s, &ids, edge).await
}

async fn boundary_members(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    ids: &[Uuid],
    edge: rules::Boundary,
) -> Result<()> {
    let label = match edge {
        rules::Boundary::Start => "start",
        rules::Boundary::End => "end",
    };
    // Group changes never create an end for a creature that missed its start.
    let members:Vec<Uuid>=sqlx::query_scalar("INSERT INTO grimoria.combat_boundaries(encounter_id,cycle,member_id,boundary)
         SELECT $1,$2,m,$4 FROM unnest($3::uuid[]) m WHERE $4='start' OR EXISTS(
           SELECT FROM grimoria.combat_boundaries WHERE encounter_id=$1 AND cycle=$2 AND member_id=m AND boundary='start'
         ) ON CONFLICT DO NOTHING RETURNING member_id")
        .bind(s.enc.id).bind(s.enc.cycle).bind(ids).bind(label).fetch_all(&mut **tx).await?;
    if label == "start" {
        s.enc.turn_members.extend(members.iter().copied());
    } else {
        s.enc.ended_turn_members.extend(members.iter().copied());
    }
    if !members.is_empty() {
        if label == "start" {
            super::creature_cones::expire_at_start(tx, scope, s, &members).await?;
        } else {
            creature_sphere::capture_end(&mut s.enc, &members)?;
        }
        let context = s.context(scope);
        rules::boundaries(tx, &context, &mut s.enc.participants, &members, edge).await?;
        s.reconcile(tx, scope.campaign, true).await?;
        let context = s.context(scope);
        creature_focus::end_incapacitated(tx, &context, &mut s.enc.participants).await?;
        summons::reconcile(tx, scope.campaign, s).await?;
        if let Some(command) = scope.cmd {
            let characters: Vec<_> = s
                .enc
                .participants
                .iter()
                .filter_map(|row| {
                    let participant = uid(row, "id")?;
                    (members.contains(&participant))
                        .then_some((uid(row, "characterId")?, participant))
                })
                .collect();
            game::sentient_turn(
                tx,
                scope.actor,
                game::ItemTurn {
                    campaign: scope.campaign,
                    session: s.session,
                    encounter: s.enc.id,
                    number: s.enc.frontier,
                    members: &characters,
                    boundary: edge,
                    command,
                },
            )
            .await?;
        }
        if label == "start" {
            help::expire(tx, scope, s, &members).await?;
            let discoverable: Vec<_> = members
                .into_iter()
                .filter(|id| {
                    s.enc
                        .participant(*id)
                        .is_ok_and(|member| !game::transformation::object::is_effective(member))
                })
                .collect();
            s.enc.discovered.extend(discoverable);
        }
    }
    Ok(())
}

pub(super) async fn join_current(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    controller: Uuid,
    participant: Uuid,
) -> Result<()> {
    if !s.enc.active_visit() || !s.enc.is_acting(controller) {
        return Ok(());
    }
    boundary_members(tx, scope, s, &[participant], rules::Boundary::Start).await?;
    sqlx::query("UPDATE grimoria.combat_visits SET members=$3 WHERE encounter_id=$1 AND visit=$2")
        .bind(s.enc.id)
        .bind(s.enc.cursor)
        .bind(&s.enc.turn_members)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
pub(super) async fn open_legendary_window(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    participant: Uuid,
) -> Result<Value> {
    if !creature_actions::eligible_ends(&s.enc)?.contains(&participant) {
        return Err(Problem::conflict(
            "Nessuna azione leggendaria disponibile alla fine di questo turno.",
        ));
    }
    boundary_members(tx, scope, s, &[participant], rules::Boundary::End).await?;
    if !s.enc.ended_turn_members.contains(&participant) {
        return Err(Problem::conflict("Questo turno è già terminato."));
    }
    let id = Uuid::new_v4();
    s.enc.legendary_window = Some(creature_actions::LegendaryWindow {
        id,
        participant,
        spent: Default::default(),
    });
    Ok(json!({"windowId":id,"visit":s.enc.frontier,"afterParticipantId":participant}))
}

pub(super) fn close_legendary_window(s: &mut Stored, id: Uuid) -> Result<Value> {
    if !s.enc.active_visit()
        || s.enc
            .legendary_window
            .as_ref()
            .is_none_or(|window| window.id != id)
    {
        return Err(Problem::conflict("La finestra leggendaria è cambiata."));
    }
    s.enc.legendary_window = None;
    Ok(json!({"windowId":id,"visit":s.enc.frontier}))
}

async fn activate(tx: &mut Tx<'_>, scope: &Scope<'_>, s: &mut Stored, row: Uuid) -> Result<()> {
    if s.enc.row_mut(row)?.total.is_none() {
        return Err(Problem::bad(
            "Assegna il totale di iniziativa alla riga prima di attivarla.",
        ));
    }
    s.enc.current_row = Some(row);
    summons::retain_live_rows(&mut s.enc);
    s.enc.acted.insert(row);
    s.enc.frontier += 1;
    s.enc.cursor = s.enc.frontier;
    s.enc.turn_members.clear();
    s.enc.ended_turn_members.clear();
    s.enc.legendary_window = None;
    boundary(tx, scope, s, row, rules::Boundary::Start).await?;
    sqlx::query(
        "INSERT INTO grimoria.combat_visits(encounter_id,visit,row_id,cycle,round,members)
         VALUES($1,$2,$3,$4,$5,$6)",
    )
    .bind(s.enc.id)
    .bind(s.enc.cursor)
    .bind(row)
    .bind(s.enc.cycle)
    .bind(s.enc.round)
    .bind(&s.enc.turn_members)
    .execute(&mut **tx)
    .await?;
    scope
        .log(
            tx,
            s,
            "combat.turn.started",
            json!({"rowId":row,"round":s.enc.round}),
        )
        .await
}
pub(super) async fn start(tx: &mut Tx<'_>, scope: &Scope<'_>, s: &mut Stored) -> Result<()> {
    if !matches!(s.enc.phase, Phase::Preparation | Phase::Initiative) {
        return Err(Problem::conflict("L’incontro è già avviato."));
    }
    summons::order_followers(&mut s.enc);
    if s.enc.rows.is_empty() || s.enc.rows.iter().any(|r| r.total.is_none()) {
        return Err(Problem::bad(
            "Assegna un totale a ogni riga prima di iniziare.",
        ));
    }
    s.enc.phase = Phase::Running;
    s.enc.round = 1;
    s.enc.cycle = 1;
    log_round(tx, scope, s).await?;
    let row = s.enc.rows[0].id;
    activate(tx, scope, s, row).await
}
pub(super) async fn move_cursor(tx: &mut Tx<'_>, s: &mut Stored, previous: bool) -> Result<bool> {
    let ids: Vec<Uuid> = s
        .enc
        .rows
        .iter()
        .filter(|r| !r.members.is_empty())
        .map(|r| r.id)
        .collect();
    let past = "SELECT visit,row_id,round,members FROM grimoria.combat_visits WHERE encounter_id=$1 AND visit<$2 AND row_id=ANY($3) ORDER BY visit DESC LIMIT 1";
    let future = "SELECT visit,row_id,round,members FROM grimoria.combat_visits WHERE encounter_id=$1 AND visit>$2 AND row_id=ANY($3) ORDER BY visit LIMIT 1";
    let found: Option<(i32, Uuid, i32, Vec<Uuid>)> =
        sqlx::query_as(if previous { past } else { future })
            .bind(s.enc.id)
            .bind(s.enc.cursor)
            .bind(&ids)
            .fetch_optional(&mut **tx)
            .await?;
    if let Some((cursor, row, round, members)) = found {
        s.enc.cursor = cursor;
        s.enc.current_row = Some(row);
        s.enc.round = round;
        s.enc.turn_members = members;
        return Ok(true);
    }
    Ok(false)
}
async fn log_round(tx: &mut Tx<'_>, scope: &Scope<'_>, s: &Stored) -> Result<()> {
    scope
        .log(tx, s, "combat.round.started", json!({"round":s.enc.round}))
        .await
}
async fn next(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    stored: &mut Stored,
    after: Uuid,
) -> Result<Uuid> {
    let s = &mut stored.enc;
    let index = s
        .rows
        .iter()
        .position(|r| r.id == after)
        .ok_or_else(Problem::missing)?;
    if let Some(r) = s.rows[index + 1..]
        .iter()
        .find(|r| !r.members.is_empty() && !s.acted.contains(&r.id))
    {
        return Ok(r.id);
    }
    // Unvisited rows moved ahead of the live cursor enter on the next cycle.
    s.round = s
        .round
        .checked_add(1)
        .ok_or_else(|| Problem::bad("Limite dei round raggiunto."))?;
    s.cycle += 1;
    s.acted.clear();
    summons::expire_cycle(tx, scope, stored).await?;
    let first = stored
        .enc
        .rows
        .iter()
        .find(|r| !r.members.is_empty())
        .map(|r| r.id)
        .ok_or_else(Problem::missing)?;
    log_round(tx, scope, stored).await?;
    Ok(first)
}
pub(super) async fn advance(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    skip: bool,
) -> Result<()> {
    if s.enc.cursor < s.enc.frontier {
        if skip {
            return Err(Problem::conflict(
                "Torna all’ultimo turno prima di saltarne uno.",
            ));
        }
        if move_cursor(tx, s, false).await? {
            return Ok(());
        }
    }
    let old = s.enc.current_row.ok_or_else(Problem::missing)?;
    boundary(tx, scope, s, old, rules::Boundary::End).await?;
    scope
        .log(
            tx,
            s,
            "combat.turn.ended",
            json!({"rowId":old,"round":s.enc.round}),
        )
        .await?;
    let mut row = next(tx, scope, s, old).await?;
    if skip {
        s.enc.acted.insert(row);
        scope
            .log(
                tx,
                s,
                "combat.turn.skipped",
                json!({"rowId":row,"round":s.enc.round}),
            )
            .await?;
        row = next(tx, scope, s, row).await?;
    }
    activate(tx, scope, s, row).await
}
pub(super) async fn correct_round(tx: &mut Tx<'_>, s: &mut Stored, n: i32) -> Result<()> {
    if !(1..=99999).contains(&n) || s.enc.cursor != s.enc.frontier {
        return Err(Problem::bad(
            "Correggi il round dal turno corrente e indica un valore positivo.",
        ));
    }
    s.enc.round = n;
    sqlx::query("UPDATE grimoria.combat_visits SET round=$3 WHERE encounter_id=$1 AND visit=$2")
        .bind(s.enc.id)
        .bind(s.enc.cursor)
        .bind(n)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
