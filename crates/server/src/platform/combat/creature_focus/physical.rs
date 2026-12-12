use super::*;
use crate::platform::{narrative, narrative_notices as notices};
use grimoria_compendium::hit_points::Mode;
use time::OffsetDateTime;

pub(in crate::platform::combat) async fn after_damage(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    rows: &[Value],
    participant: Uuid,
    damage: u64,
) -> Result<Option<Uuid>> {
    if damage == 0 {
        return Ok(None);
    }
    let row = &rows[creature_index(rows, participant)?];
    let Some(state) = focus(row)? else {
        return Ok(None);
    };
    if progression_benefit(tx, row, &state, "damage").await?.0 {
        return Ok(None);
    }
    let dc = game::concentration::damage_dc(&state.edition, damage);
    request(tx, context, rows, participant, &state, dc, "damage")
        .await
        .map(Some)
}

async fn progression_benefit(
    tx: &mut Tx<'_>,
    row: &Value,
    state: &Focus,
    trigger: &str,
) -> Result<(bool, bool)> {
    let Source::Spell {
        spell,
        release,
        school,
        ..
    } = &state.source
    else {
        return Ok((false, false));
    };
    let Some(value) = row
        .get("creatureProgression")
        .filter(|value| !value.is_null())
    else {
        return Ok((false, false));
    };
    let progression: Progression =
        serde_json::from_value(value.clone()).map_err(|_| Problem::internal())?;
    let source = progression.source;
    Ok(sqlx::query_as(include_str!("progression.sql"))
        .bind(source.release_id)
        .bind(source.entry_id)
        .bind(source.revision)
        .bind(i32::from(progression.level))
        .bind(trigger)
        .bind(school)
        .bind(release)
        .bind(&spell.entry_id)
        .bind(grimoria_compendium::legacy::focused_casting_pins())
        .fetch_one(&mut **tx)
        .await?)
}

fn save_modifier(row: &Value) -> Option<i32> {
    let block = &row["statBlock"];
    let explicit = block["saves"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|save| save["ability"] == "con")
        .and_then(|save| save["bonus"].as_i64());
    let calculated = block["abilities"]["con"]
        .as_i64()
        .filter(|score| (1..=30).contains(score))
        .map(|score| (score - 10).div_euclid(2));
    i32::try_from(explicit.or(calculated)?).ok()
}

pub(super) async fn request(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    rows: &[Value],
    participant: Uuid,
    state: &Focus,
    dc: i32,
    trigger: &'static str,
) -> Result<Uuid> {
    let row = &rows[creature_index(rows, participant)?];
    let controller = context.controller(row);
    let owner = if let Some(controller) = controller {
        let current = rows
            .iter()
            .find(|row| uid(row, "characterId") == Some(controller));
        let enrollment: Option<(Uuid, OffsetDateTime)> = sqlx::query_as(
            "SELECT c.account_id,m.joined_at FROM grimoria.characters c
             JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
             JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
             WHERE c.campaign_id=$1 AND c.id=$2 AND c.status='active' AND m.role='player' AND m.revoked_at IS NULL",
        ).bind(context.campaign).bind(controller).fetch_optional(&mut **tx).await?;
        enrollment.filter(|(account, joined)| {
            current.is_some_and(|row| {
                uid(row, "account") == Some(*account)
                    && uid(row, "epoch")
                        == Some(game::membership_epoch(context.campaign, *account, *joined))
            })
        })
    } else {
        None
    };
    let id = Uuid::new_v4();
    let (_, advantage) = progression_benefit(tx, row, state, trigger).await?;
    let effect_state =
        json!({"effects":row.get("ruleEffects").cloned().unwrap_or_else(|| json!([]))});
    let (effect_advantage, disadvantage) =
        effects::roll_condition_modes(&effect_state, "saving-throw.con")?;
    let mode = match (advantage || effect_advantage, disadvantage) {
        (true, false) => "advantage",
        (false, true) => "disadvantage",
        _ => "normal",
    };
    sqlx::query(
        "INSERT INTO grimoria.narrative_rolls
        (id,campaign_id,session_id,author_id,kind,stat,label,instructions,mode,dc,public_dc,adjustment)
        VALUES($1,$2,$3,$4,'save','saving-throw.con','Concentrazione','Tira fisicamente e inserisci il totale del tiro salvezza.',$5,$6,false,0)",
    ).bind(id).bind(context.campaign).bind(context.session).bind(context.actor.account_id)
        .bind(mode).bind(dc).execute(&mut **tx).await?;
    let resolution_mode = mode_name(rules::creature_health_mode(row)?);
    sqlx::query(
        "INSERT INTO grimoria.creature_concentration_checks
        (roll_id,campaign_id,encounter_id,participant_id,concentration_id,trigger_command_id,trigger,resolution_mode,
         controller_id,account_id,joined_at,target_name,modifier)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    ).bind(id).bind(context.campaign).bind(context.encounter).bind(participant).bind(state.id)
        .bind(context.command_id.ok_or_else(Problem::internal)?).bind(trigger).bind(resolution_mode)
        .bind(controller.filter(|_| owner.is_some())).bind(owner.map(|value|value.0)).bind(owner.map(|value|value.1))
        .bind(row["name"].as_str().ok_or_else(Problem::internal)?).bind(save_modifier(row))
        .execute(&mut **tx).await?;
    if let Some((account, _)) = owner {
        notices::enqueue(
            tx,
            context.campaign,
            Some(context.session),
            context.actor.account_id,
            account,
            controller,
            "roll",
            id,
            &notices::NoticePolicy::default(),
        )
        .await?;
    }
    refresh_roll(tx, context.campaign, owner.map(|value| value.0)).await?;
    Ok(id)
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Automatic => "automatic",
        Mode::Assisted => "assisted",
        Mode::Manual => "manual",
    }
}

pub(in crate::platform::combat) async fn restrict_checks(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: Uuid,
    mode: Mode,
) -> Result<()> {
    let mode = mode_name(mode);
    if mode == "automatic" {
        return Ok(());
    }
    sqlx::query(
        "UPDATE grimoria.creature_concentration_checks SET resolution_mode=$3
        WHERE encounter_id=$1 AND participant_id=$2 AND retired_at IS NULL AND outcome IS NULL
          AND (resolution_mode='automatic' OR (resolution_mode='assisted' AND $3='manual'))",
    )
    .bind(context.encounter)
    .bind(participant)
    .bind(mode)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(in crate::platform::combat) async fn retire_checks(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    encounter: Uuid,
    participant: Uuid,
    focus: Option<Uuid>,
) -> Result<()> {
    let retired: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "UPDATE grimoria.creature_concentration_checks
         SET retired_at=clock_timestamp(),status=CASE WHEN status='pending' THEN 'cancelled' ELSE status END,
             revision=revision+CASE WHEN status='pending' THEN 1 ELSE 0 END
         WHERE encounter_id=$1 AND participant_id=$2 AND ($3::uuid IS NULL OR concentration_id=$3) AND retired_at IS NULL
         RETURNING roll_id,account_id",
    ).bind(encounter).bind(participant).bind(focus).fetch_all(&mut **tx).await?;
    if retired.is_empty() {
        return Ok(());
    }
    let mut recipients = Vec::new();
    for (roll, owner) in retired {
        if let Some(owner) = owner {
            notices::retire(tx, campaign, owner, "roll", roll, false).await?;
            if !recipients.contains(&owner) {
                recipients.push(owner);
            }
        }
    }
    if !recipients.is_empty() {
        narrative::changed(tx, campaign, &recipients, "narrative.notices").await?;
    }
    narrative::changed(tx, campaign, &recipients, "narrative.rolls").await
}

async fn refresh_roll(tx: &mut Tx<'_>, campaign: Uuid, account: Option<Uuid>) -> Result<()> {
    if let Some(account) = account {
        narrative::changed(tx, campaign, &[account], "narrative.notices").await?;
    }
    narrative::changed(tx, campaign, account.as_slice(), "narrative.rolls").await
}

#[derive(sqlx::FromRow)]
struct LockedCheck {
    concentration_id: Uuid,
    controller_id: Option<Uuid>,
    account_id: Option<Uuid>,
    joined_at: Option<OffsetDateTime>,
    status: String,
    revision: i32,
    total: Option<i32>,
    outcome: Option<String>,
    dc: i32,
    resolution_mode: String,
    retired: bool,
}

pub(in crate::platform) async fn change_roll(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    roll: Uuid,
    participant: Uuid,
    actor: &game::GameActor,
    input: &narrative_rolls::Change,
) -> Result<Option<Value>> {
    let encounter: Option<Uuid> = sqlx::query_scalar(
        "SELECT encounter_id FROM grimoria.creature_concentration_checks WHERE (campaign_id,roll_id,participant_id)=($1,$2,$3)",
    ).bind(campaign).bind(roll).bind(participant).fetch_optional(&mut **tx).await?;
    let Some(encounter) = encounter else {
        return Ok(None);
    };
    crate::platform::catalog::provenance::ensure_safe(tx, campaign).await?;
    game::concentration::lock(tx, campaign).await?;
    game::inventory::lock_campaign(tx, campaign, false).await?;
    let mut stored = load(tx, campaign, Some(encounter), true)
        .await?
        .ok_or_else(Problem::missing)?;
    let row = sqlx::query_as::<_, LockedCheck>(
        "SELECT q.concentration_id,q.controller_id,q.account_id,q.joined_at,q.status,q.revision,q.total,q.outcome,
                r.dc,q.resolution_mode,q.retired_at IS NOT NULL AS retired
         FROM grimoria.creature_concentration_checks q JOIN grimoria.narrative_rolls r ON (r.campaign_id,r.id)=(q.campaign_id,q.roll_id)
         WHERE q.roll_id=$1 FOR UPDATE OF q",
    ).bind(roll).fetch_one(&mut **tx).await?;
    let subject = stored.enc.participant(participant).ok();
    if !actor.is_dm {
        let controller = row.controller_id.ok_or_else(Problem::missing)?;
        let enrolled = projection::viewers(tx, campaign)
            .await?
            .iter()
            .any(|viewer| {
                viewer.account == actor.account_id
                    && viewer.epoch == actor.membership_epoch
                    && viewer.character == controller
                    && projection::enrolled(&stored, viewer)
            });
        if !enrolled
            || row.account_id != Some(actor.account_id)
            || row.joined_at != Some(actor.joined_at)
            || !subject.is_some_and(suppression::present)
            || subject.and_then(|subject| stored.controller(subject)) != Some(controller)
        {
            return Err(Problem::missing());
        }
    }
    if input.attack_hit.is_some()
        || input.attack_critical.is_some()
        || input.expected_help_id.is_some()
    {
        return Err(Problem::bad("Questo tiro verifica la concentrazione."));
    }
    match input.action.as_str() {
        "answer"
            if !actor.is_dm && input.total.is_some() && input.concentration_outcome.is_none() =>
        {
            ()
        }
        "correct" if actor.is_dm && input.total.is_some() => (),
        "cancel"
            if actor.is_dm && input.total.is_none() && input.concentration_outcome.is_none() =>
        {
            ()
        }
        _ => return Err(Problem::forbidden()),
    }
    let meta = game::CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(done) = game::reserve(
        tx,
        campaign,
        actor,
        &meta,
        "narrative.roll.change",
        &(roll, participant, input),
    )
    .await?
    {
        return Ok(Some(done));
    }
    let active = !row.retired
        && stored.enc.phase != Phase::Concluded
        && game::live_session(tx, campaign).await? == Some(stored.session)
        && subject.is_some_and(suppression::present)
        && subject
            .map(focus)
            .transpose()?
            .flatten()
            .is_some_and(|state| state.id == row.concentration_id);
    let historical_correction = actor.is_dm
        && input.action == "correct"
        && row.status == "answered"
        && input.concentration_outcome.is_none();
    if row.revision != input.expected_revision
        || row.status == "cancelled"
        || (input.action == "answer" && row.status != "pending")
        || (!active && !historical_correction)
    {
        return Err(stale());
    }
    if !actor.is_dm {
        notices::allow_communication(tx, campaign).await?;
    }
    let previous = stored.clone();
    let physical_dice = if active && row.status == "pending" && input.total.is_some() {
        let index = creature_index(&stored.enc.participants, participant)?;
        let member = &mut stored.enc.participants[index];
        super::super::physical_save_dice::consume_creature(
            member,
            effects::CheckScope::Concentration,
            roll,
            input.expected_physical_dice.as_deref(),
        )?
    } else {
        effects::verify_physical_dice(None, input.expected_physical_dice.as_deref())?;
        Vec::new()
    };
    let decision = if active {
        input.concentration_outcome.or_else(|| match input.total {
            None => Some(game::concentration::Decision::Retained),
            Some(total) if row.resolution_mode == "automatic" => Some(if total >= row.dc {
                game::concentration::Decision::Retained
            } else {
                game::concentration::Decision::Lost
            }),
            Some(_) => None,
        })
    } else {
        None
    };
    let next = if input.action == "cancel" {
        "cancelled"
    } else {
        "answered"
    };
    let outcome = decision.map(|decision| match decision {
        game::concentration::Decision::Retained => "retained",
        game::concentration::Decision::Lost => "lost",
    });
    let revision: i32 = sqlx::query_scalar("UPDATE grimoria.creature_concentration_checks SET status=$2,total=$3,
        revision=revision+1,outcome=CASE WHEN $4 THEN $5 ELSE outcome END WHERE roll_id=$1 RETURNING revision")
        .bind(roll).bind(next).bind(input.total).bind(active).bind(outcome).fetch_one(&mut **tx).await?;
    if let Some(owner) = row.account_id {
        notices::retire(tx, campaign, owner, "roll", roll, false).await?;
    }
    if matches!(decision, Some(game::concentration::Decision::Lost)) {
        let scope = Scope {
            campaign,
            actor,
            cmd: Some(meta.command_id),
        };
        let context = stored.context(&scope);
        finish(
            tx,
            &context,
            &mut stored.enc.participants,
            participant,
            row.concentration_id,
            "failedSave",
        )
        .await?;
        end_incapacitated(tx, &context, &mut stored.enc.participants).await?;
    }
    if !physical_dice.is_empty() || matches!(decision, Some(game::concentration::Decision::Lost)) {
        stored.persist(tx).await?;
        projection::notify(tx, campaign, Some(&previous), Some(&stored)).await?;
    }
    let mut after = json!({"_dmDetails":true,"encounterId":encounter,"participantId":participant,"rollId":roll,
        "status":next,"total":input.total,"concentrationOutcome":outcome});
    if !physical_dice.is_empty() {
        after["physicalDice"] = json!(physical_dice);
    }
    game::record_event(
        tx,
        campaign,
        actor,
        game::GameEvent {
            kind: "combat.creature_concentration_check",
            session_id: Some(stored.session),
            character_id: None,
            command_id: Some(meta.command_id),
            before: json!({"status":row.status,"total":row.total,"outcome":row.outcome}),
            after,
            disclosure: None,
        },
    )
    .await?;
    let done = json!({"id":roll,"revision":revision});
    game::complete(tx, campaign, actor, &meta, &done).await?;
    refresh_roll(tx, campaign, row.account_id).await?;
    Ok(Some(done))
}
