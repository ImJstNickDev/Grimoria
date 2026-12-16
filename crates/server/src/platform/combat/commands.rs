use super::{creature_focus, model::*, *};
use std::collections::BTreeSet;

pub(super) async fn apply(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    c: &Command,
) -> Result<()> {
    let p = &c.payload;
    let kind = c.kind.as_str();
    if matches!(
        kind,
        "nextTurn" | "skipTurn" | "previousTurn" | "correctRound"
    ) && s.enc.phase != Phase::Running
    {
        return Err(Problem::conflict("Avvia i turni prima di procedere."));
    }
    let mut detail = json!({});
    match kind {
        "requestInitiative" => initiative::request(tx, scope, s, p).await?,
        "cancelInitiative" => {
            if s.enc.phase != Phase::Initiative {
                return Err(Problem::conflict("Nessuna raccolta aperta."));
            }
            initiative::retire(tx, scope.campaign, s).await?;
            s.enc.phase = Phase::Preparation;
            s.roll = None;
        }
        "initiative" => {
            let id = required(p, "rowId")?;
            let total: i32 = decode(p["total"].clone())?;
            if let Some(roll) = s.roll
                && s.enc.phase == Phase::Initiative
            {
                let targets = s.enc.row_mut(id)?.members.clone();
                for m in targets {
                    if let Some(cid) = uid(s.enc.participant(m)?, "characterId") {
                        narrative_rolls::correct_initiative(
                            tx,
                            scope.campaign,
                            scope.actor,
                            c.command_id,
                            (roll, cid),
                            total,
                        )
                        .await?;
                    }
                }
            }
            s.enc.row_mut(id)?.total = Some(total);
            s.enc.sort();
            summons::order_followers(&mut s.enc);
            detail = json!({"rowId":id,"total":total});
        }
        "startTurns" => {
            turns::start(tx, scope, s).await?;
            initiative::retire(tx, scope.campaign, s).await?;
        }
        "nextTurn" | "skipTurn" => turns::advance(tx, scope, s, kind == "skipTurn").await?,
        "previousTurn" => {
            if !turns::move_cursor(tx, s, true).await? {
                return Err(Problem::conflict("È il primo turno disponibile."));
            }
        }
        "openLegendaryWindow" => {
            let id = required(p, "participantId")?;
            detail = turns::open_legendary_window(tx, scope, s, id).await?;
        }
        "closeLegendaryWindow" => {
            detail = turns::close_legendary_window(s, required(p, "windowId")?)?;
        }
        "advanceSurvivor" => {
            detail = survivor_advancement::command(tx, scope, s, p.clone()).await?;
        }
        "chooseSurvivorTalent" => {
            detail = survivor_talents::command(tx, scope, s, p.clone()).await?;
        }
        "chooseSceneBranch" => {
            detail = scene_branches::choose(tx, scope, &mut s.enc, p.clone()).await?;
        }
        "createdObject" => {
            detail = created_objects::command(tx, scope, s, p.clone()).await?;
        }
        "attestMountedPosition" => {
            detail = mounted::attest(s, scope, p.clone())?;
        }
        "applyVehicleDamage" => {
            detail = vehicles::damage(tx, scope, &mut s.enc, p.clone()).await?;
        }
        "operateSiegeWeapon" => {
            detail = vehicles::operate(tx, scope, &mut s.enc, p.clone()).await?;
        }
        "grantHelp" => {
            detail = help::grant(tx, scope, s, p.clone()).await?;
        }
        "withdrawHelp" => {
            detail = help::withdraw(s, p.clone(), scope.actor.is_dm)?;
        }
        "creatureAction" => {
            detail = creature_actions::apply(tx, scope, s, p.clone()).await?;
        }
        "creatureAntimagic" => {
            detail = super::creature_cones::command(tx, scope, s, p.clone()).await?;
        }
        "moveCreatureSphere" => {
            detail = creature_sphere::move_sphere(tx, scope, s, decode(p.clone())?).await?;
        }
        "resolveCreatureSphereEnd" => {
            detail = creature_sphere::resolve_end(tx, scope, s, decode(p.clone())?).await?;
        }
        "resolveHitReaction" => {
            let context = s.context(scope);
            detail = hit_reactions::resolve(tx, &context, s, p.clone()).await?;
        }
        "resolveDamageReaction" => {
            let context = s.context(scope);
            detail = damage_reactions::resolve(tx, &context, s, p.clone()).await?;
        }
        "attestCreatureContact" | "resolveRetaliation" => {
            let context = s.context(scope);
            detail = if kind == "attestCreatureContact" {
                retaliations::contact(tx, &context, s, p.clone()).await?
            } else {
                retaliations::resolve(tx, &context, s, p.clone()).await?
            };
        }
        "escapeCreatureGrapple" => {
            detail = grapples::escape(tx, scope, s, p.clone()).await?;
        }
        "bindClassicGrapple" => {
            detail = grapples::classic::bind(tx, scope, s, p.clone()).await?;
        }
        "beginClassicGrappleEscape" => {
            detail = grapples::classic::begin(tx, scope, s, p.clone()).await?;
        }
        "resolveClassicGrappleEscape" => {
            detail = grapples::classic::resolve(tx, scope, s, p.clone()).await?;
        }
        "prepareItemAttackReplacement" => {
            detail = item_attack_replacement::prepare(tx, scope, s, p.clone()).await?;
        }
        "resolveItemAttackReplacement" => {
            detail = item_attack_replacement::resolve(tx, scope, s, p.clone()).await?;
        }
        "cleanseItemCondition" => {
            detail = item_cleansing::apply(tx, scope, s, p.clone()).await?;
        }
        "escapeCreatureWeb" | "damageCreatureWeb" => {
            detail = webs::command(tx, scope, s, kind, p.clone()).await?;
        }
        "correctRound" => turns::correct_round(tx, s, decode(p["round"].clone())?).await?,
        "reorder" => {
            let ids: Vec<Uuid> = decode(p["rows"].clone())?;
            if ids.len() != s.enc.rows.len()
                || ids.iter().copied().collect::<BTreeSet<_>>()
                    != s.enc.rows.iter().map(|r| r.id).collect()
            {
                return Err(Problem::bad(
                    "L’ordine deve comprendere ogni riga una volta.",
                ));
            }
            s.enc
                .rows
                .sort_by_key(|r| ids.iter().position(|v| *v == r.id));
            summons::order_followers(&mut s.enc);
            detail = json!({"rows":ids});
        }
        "returnCreature" => {
            let participant = required(p, "participantId")?;
            let source = required(p, "sourceEncounterId")?;
            library::return_creature(tx, scope, s, source, participant).await?;
            assign_controller(tx, scope, s, p).await?;
            let context = s.context(scope);
            creature_focus::end_incapacitated(tx, &context, &mut s.enc.participants).await?;
            detail = json!({"sourceEncounterId":source});
        }
        "control" => {
            let id = required(p, "participantId")?;
            let previous = uid(s.enc.participant(id)?, "controller");
            assign_controller(tx, scope, s, p).await?;
            let controller = uid(s.enc.participant(id)?, "controller");
            if previous != controller {
                creature_focus::retire_checks(tx, scope.campaign, s.enc.id, id, None).await?;
                summons::phase_control(tx, scope, s, id, controller).await?;
            }
            detail = json!({"controller":p["controller"]});
        }
        "reinforce" => {
            if let Some(ids) = p.get("characters") {
                let before = s.enc.participants.len();
                for cid in decode::<Vec<Uuid>>(ids.clone())? {
                    library::add_character(tx, scope.campaign, &mut s.enc, cid).await?;
                }
                library::record_character_entries(tx, s.enc.id, &s.enc.participants[before..])
                    .await?;
            }
            let seeds = decode(p.get("creatures").cloned().unwrap_or(json!([])))?;
            library::add_creatures(tx, scope.campaign, scope.actor, &mut s.enc, seeds).await?;
        }
        "summon" => detail = summons::create(tx, scope, s, p).await?,
        "summonPhase" => detail = summons::create_phase(tx, scope, s, p).await?,
        "restoreSummon" => detail = summons::restore(tx, scope, s, p).await?,
        "attestSummonProperty" | "recoverSummon" => {
            detail = summons::item_change(tx, scope, s, kind, p).await?;
        }
        "dismissSummon" | "expireSummon" | "dispelObjectForm" => {
            detail = summons::end(tx, scope, s, kind, p).await?
        }
        "bindCreatureCall"
        | "reattestCreatureCall"
        | "scheduleBoundCreatureCall"
        | "placeBoundCreatureCall"
        | "dismissBoundCreatureCall"
        | "attestBoundCreatureElapsedTime"
        | "attestBoundCreatureReformation"
        | "transferBoundCreatureCall"
        | "detachBoundCreatureCall" => {
            detail = bound_creature_calls::command(tx, scope, s, kind, p).await?;
        }
        "remove" | "regroup" => {
            let pid = required(p, "participantId")?;
            let member = s.enc.participant(pid)?.clone();
            if uid(&member, "summonId").is_some() {
                return Err(Problem::conflict(
                    "Usa la cessazione prevista dalla fonte dell’evocazione.",
                ));
            }
            let old = required(&member, "rowId")?;
            if uid(p, "rowId") == Some(old) && kind == "regroup" {
                return Err(Problem::bad("La creatura è già nel gruppo."));
            }
            let bound_followers = if kind == "regroup" {
                bound_creature_calls::regrouping_with_bearer(tx, s, pid).await?
            } else {
                Vec::new()
            };
            if s.enc.current_row == Some(old)
                && s.enc
                    .row_mut(old)?
                    .members
                    .iter()
                    .all(|member| *member == pid || bound_followers.contains(member))
            {
                return Err(Problem::conflict(
                    "Avanza a un’altra riga o concludi l’incontro prima di rimuovere l’unico partecipante di turno.",
                ));
            }
            if kind == "regroup" && member["kind"] == "character" && p.get("rowId").is_some() {
                return Err(Problem::bad(
                    "Associa le creature al turno del personaggio.",
                ));
            }
            if kind == "remove" {
                let despawn = p
                    .get("despawn")
                    .map(|value| decode(value.clone()))
                    .transpose()?
                    .unwrap_or(false);
                remove_participant(tx, scope, s, pid, despawn).await?;
            }
            if kind == "regroup" {
                s.enc.unlink(pid);
                let target = if let Some(row_id) = uid(p, "rowId") {
                    s.enc.row_mut(row_id)?.members.push(pid);
                    row_id
                } else {
                    let id = Uuid::new_v4();
                    s.enc.rows.push(Row {
                        id,
                        name: member["name"].as_str().unwrap_or("Creatura").into(),
                        total: None,
                        members: vec![pid],
                    });
                    id
                };
                s.enc
                    .participants
                    .iter_mut()
                    .find(|v| uid(v, "id") == Some(pid))
                    .unwrap()["rowId"] = json!(target);
                for id in bound_followers {
                    s.enc.unlink(id);
                    s.enc.row_mut(target)?.members.push(id);
                    let follower = s
                        .enc
                        .participants
                        .iter_mut()
                        .find(|row| uid(row, "id") == Some(id))
                        .ok_or_else(Problem::internal)?;
                    follower["rowId"] = json!(target);
                }
                for follower in &mut s.enc.participants {
                    if uid(follower, "initiativeFollows").is_some()
                        && (uid(follower, "summonCreatorParticipant") == Some(pid)
                            || uid(&member, "characterId")
                                .is_some_and(|id| uid(follower, "summoner") == Some(id)))
                    {
                        follower["initiativeFollows"] = json!(target);
                    }
                }
                summons::order_followers(&mut s.enc);
            }
            detail = json!({"participantId":pid,"name":member["name"]});
        }
        "visibility" | "rename" => {
            let pid = required(p, "participantId")?;
            let member = s
                .enc
                .participants
                .iter_mut()
                .find(|v| uid(v, "id") == Some(pid))
                .ok_or_else(Problem::missing)?;
            if kind == "visibility" {
                let v: Visibility = decode(p["visibility"].clone())?;
                member["visibility"] = json!(v);
            } else {
                if member["kind"] == "character" {
                    return Err(Problem::bad(
                        "Il nome del personaggio proviene dalla scheda.",
                    ));
                }
                let name = p["name"]
                    .as_str()
                    .map(str::trim)
                    .filter(|n| !n.is_empty() && n.chars().count() <= 140)
                    .ok_or_else(|| Problem::bad("Indica un nome della creatura."))?;
                member["name"] = json!(name);
                let row = required(member, "rowId")?;
                let row = s.enc.row_mut(row)?;
                if row.members.len() == 1 {
                    row.name = name.into();
                }
            }
            detail = json!({"participantId":pid});
        }
        "setMode" => {
            s.enc.mode = decode(p["mode"].clone())?;
            detail = json!({"mode":s.enc.mode});
        }
        "conclude" => {
            finish(tx, scope, s).await?;
        }
        "adoptSidekick" | "advanceSidekick" => {
            detail = sidekick::command(tx, scope, s, kind, p).await?;
        }
        kind if creature_focus::is_command(kind) => {
            detail = creature_focus::command(tx, scope, s, kind, p).await?;
        }
        "creatureHp"
        | "creatureLife"
        | "condition"
        | "magicSuppression"
        | "economy"
        | "configureEconomy"
        | "anchorEffect"
        | "resumeEffect"
        | "endEffect"
        | "endCreatureForm"
        | "resolveCreatureEffectSave" => {
            let context = s.context(scope);
            let object_body = kind == "creatureHp"
                && game::transformation::object::is_effective(
                    s.enc.participant(required(p, "participantId")?)?,
                );
            let observed = if matches!(kind, "creatureHp" | "creatureLife") {
                let pid = required(p, "participantId")?;
                let old = s.enc.participant(pid)?;
                (old["hp"].as_i64().unwrap_or(0) > 0 && old["visibility"]["health"] == true)
                    .then(|| (pid, old["hp"].clone(), old["maxHp"].clone()))
            } else {
                None
            };
            detail = rules::command(tx, &context, &mut s.enc.participants, kind, p.clone()).await?;
            if kind == "economy" && p["operation"] == "spend" {
                let participant = required(p, "participantId")?;
                if s.is_acting(participant)
                    && let Some(member) = s
                        .enc
                        .participants
                        .iter_mut()
                        .find(|row| uid(row, "id") == Some(participant))
                {
                    creature_actions::close_recharge(member, s.enc.frontier)?;
                }
            }
            if matches!(
                kind,
                "creatureHp"
                    | "creatureLife"
                    | "condition"
                    | "magicSuppression"
                    | "endEffect"
                    | "endCreatureForm"
                    | "resolveCreatureEffectSave"
            ) {
                creature_focus::end_incapacitated(tx, &context, &mut s.enc.participants).await?;
            }
            if kind == "creatureHp" {
                let participant = required(p, "participantId")?;
                if !object_body && let Some(damage) = detail["after"]["totalDamage"].as_u64() {
                    if let Some(roll) = creature_focus::after_damage(
                        tx,
                        &context,
                        &s.enc.participants,
                        participant,
                        damage,
                    )
                    .await?
                    {
                        detail["after"]["concentrationRollId"] = json!(roll);
                    }
                }
                if detail["operation"] == "hp.rules_configured" {
                    let mode = rules::creature_health_mode(s.enc.participant(participant)?)?;
                    creature_focus::restrict_checks(tx, &context, participant, mode).await?;
                }
            }
            if let Some((pid, hp, max)) = observed {
                let subject = s
                    .enc
                    .participants
                    .iter_mut()
                    .find(|p| uid(p, "id") == Some(pid))
                    .ok_or_else(Problem::missing)?;
                if subject["hp"] == 0 {
                    subject["lastObservedHealth"] = json!({"hp":hp,"maxHp":max});
                }
            }
            if matches!(kind, "creatureHp" | "creatureLife") {
                let id = required(p, "participantId")?;
                if kind == "creatureLife"
                    && let (Some(before), Some(after)) = (
                        detail["before"]["dead"].as_bool(),
                        detail["after"]["dead"].as_bool(),
                    )
                    && before != after
                {
                    bound_creature_calls::observe_creature_life(tx, scope, s, id, after).await?;
                }
                summons::update_health(tx, scope, s, id).await?;
                if s.enc
                    .participant(id)
                    .is_ok_and(|row| row["dead"] == true || row["life"] == "dead")
                {
                    bound_creature_calls::on_death(tx, scope, s, id, None).await?;
                }
            }
        }
        _ => return Err(Problem::bad("Comando dell’incontro sconosciuto.")),
    }
    if let Some(action) = detail.get("operation").cloned() {
        detail["action"] = action;
    }
    if let Some(pid) = uid(p, "participantId") {
        detail["participantId"] = json!(pid);
        if let Ok(subject) = s.enc.participant(pid) {
            detail["name"] = subject["name"].clone();
        }
    }
    detail["operation"] = json!(kind);
    detail["round"] = json!(s.enc.round);
    scope.log(tx, s, "combat.command", detail).await
}
pub(super) async fn remove_participant(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    pid: Uuid,
    despawn: bool,
) -> Result<()> {
    let member = s.enc.participant(pid)?.clone();
    let old = required(&member, "rowId")?;
    item_attack_replacement::retire(tx, scope.campaign, s.enc.id, Some(pid)).await?;
    if uid(&member, "characterId").is_some() {
        close_character_entries(tx, s.enc.id, Some(pid)).await?;
    }
    let context = s.context(scope);
    rules::suspend(tx, &context, &mut s.enc.participants, Some(pid)).await?;
    if despawn {
        creature_focus::despawn(tx, &context, &mut s.enc.participants, pid).await?;
    } else {
        creature_focus::suspend(tx, &context, &mut s.enc.participants, Some(pid)).await?;
    }
    if let Some(cid) = uid(&member, "characterId") {
        if let (Some(roll), Some(owner)) = (s.roll, uid(&member, "account")) {
            narrative_rolls::retire_run_rolls(tx, scope.campaign, owner, cid, &[roll]).await?;
        }
        for v in &mut s.enc.participants {
            if uid(v, "controller") == Some(cid) {
                let id = required(v, "id")?;
                creature_focus::retire_checks(tx, scope.campaign, s.enc.id, id, None).await?;
                v["controller"] = Value::Null;
            }
            if uid(v, "initiativeFollows") == Some(old) {
                v.as_object_mut()
                    .ok_or_else(Problem::internal)?
                    .remove("initiativeFollows");
            }
        }
    }
    summons::phase_control(tx, scope, s, pid, None).await?;
    if let Some(target) = s
        .enc
        .participants
        .iter_mut()
        .find(|row| uid(row, "id") == Some(pid))
    {
        grapples::remove_target(tx, &context, target).await?;
    }
    bound_creature_calls::record_absence(tx, scope, s, pid, despawn).await?;
    s.enc.participants.retain(|v| uid(v, "id") != Some(pid));
    help::remove(&mut s.enc, pid);
    s.enc.unlink(pid);
    Ok(())
}

pub(super) async fn finish(tx: &mut Tx<'_>, scope: &Scope<'_>, s: &mut Stored) -> Result<()> {
    super::creature_cones::end_encounter(tx, scope, s).await?;
    created_objects::archive(tx, scope.campaign, s).await?;
    item_attack_replacement::retire(tx, scope.campaign, s.enc.id, None).await?;
    close_character_entries(tx, s.enc.id, None).await?;
    let context = s.context(scope);
    summons::conclude(tx, scope, s).await?;
    creature_focus::suspend(tx, &context, &mut s.enc.participants, None).await?;
    rules::suspend(tx, &context, &mut s.enc.participants, None).await?;
    initiative::retire(tx, scope.campaign, s).await?;
    s.enc.help.clear();
    s.enc.legendary_window = None;
    s.enc.phase = Phase::Concluded;
    s.enc.current_row = None;
    Ok(())
}

async fn close_character_entries(
    tx: &mut Tx<'_>,
    encounter: Uuid,
    participant: Option<Uuid>,
) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.combat_character_participations SET left_at=statement_timestamp()
         WHERE encounter_id=$1 AND left_at IS NULL AND ($2::uuid IS NULL OR participant_id=$2)",
    )
    .bind(encounter)
    .bind(participant)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn assign_controller(
    tx: &mut Tx<'_>,
    scope: &Scope<'_>,
    s: &mut Stored,
    payload: &Value,
) -> Result<()> {
    let pid = required(payload, "participantId")?;
    let controller: Option<Uuid> = decode(payload["controller"].clone())?;
    if let Some(cid) = controller {
        let eligible = projection::viewers(tx, scope.campaign)
            .await?
            .into_iter()
            .any(|v| v.character == cid && projection::enrolled(s, &v));
        if !eligible {
            return Err(Problem::bad(
                "Seleziona un personaggio attivo dell’incontro.",
            ));
        }
    }
    let creature = s
        .enc
        .participants
        .iter_mut()
        .find(|p| uid(p, "id") == Some(pid))
        .ok_or_else(Problem::missing)?;
    if creature["kind"] == "character" {
        return Err(Problem::bad(
            "Il controllo del personaggio proviene dalla campagna.",
        ));
    }
    if uid(creature, "summonCreatorParticipant").is_some() {
        return Err(Problem::conflict(
            "Il controllo dipende dalla creatura che ha evocato il servitore.",
        ));
    }
    if uid(creature, "summonId").is_some()
        && controller.is_some()
        && (controller != uid(creature, "summoner") || creature["summonControlLost"] == true)
    {
        return Err(Problem::conflict(
            "Il controllo dipende dalla fonte dell’evocazione.",
        ));
    }
    creature["controller"] = json!(controller);
    Ok(())
}
