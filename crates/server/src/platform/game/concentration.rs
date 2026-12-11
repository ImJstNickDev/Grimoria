use grimoria_compendium::{builder::EntryRef, magic::Edition};
use serde_json::{Value, json};
use sqlx::types::Json as DbJson;
use std::collections::BTreeSet;
use uuid::Uuid;

use super::{
    GameActor, GameEvent, Tx, changed_for_character,
    effects::timing::{Boundary, Duration},
    record_event,
};
use crate::platform::{
    Problem, Result,
    builder::storage::{SheetReference, pin_reference},
    narrative_rolls,
};

mod checks;
mod completion;
pub(in crate::platform) use checks::{
    ConcentrationDamage, Decision, Environment, RollResult, after_hit_points, apply_roll,
    damage_dc, lock_roll, request_environment, restrict_pending,
};
pub(super) use completion::{complete_form, form_completion};

/// Lock before taking encounter, sheet or concentration-roll locks. Ending
/// concentration can update dependent effects on multiple sheets.
pub(in crate::platform) async fn lock(tx: &mut Tx<'_>, campaign: Uuid) -> Result<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 77385))")
        .bind(campaign.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(in crate::platform) async fn current(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM grimoria.character_concentrations
         WHERE campaign_id=$1 AND character_id=$2 AND ended_at IS NULL",
    )
    .bind(campaign)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?)
}

pub(in crate::platform) async fn set_duration(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    id: Uuid,
    duration: Option<Duration>,
    save_advantage: Option<bool>,
) -> Result<()> {
    let updated = sqlx::query(
        "UPDATE grimoria.character_concentrations f SET
         duration=CASE WHEN EXISTS (SELECT FROM grimoria.catalog_entries e
           WHERE (e.release_id,e.entry_id,e.revision)=(f.release_id,f.entry_id,f.source_revision)
             AND e.entry#>>'{data,transformation,concentrationCompletion}'='untilDispelled')
           THEN NULL ELSE $4 END,save_advantage=COALESCE($5,save_advantage)
         WHERE campaign_id=$1 AND character_id=$2 AND id=$3 AND ended_at IS NULL",
    )
    .bind(campaign)
    .bind(character)
    .bind(id)
    .bind(duration.map(DbJson))
    .bind(save_advantage)
    .execute(&mut **tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(stale());
    }
    Ok(())
}

pub(in crate::platform) struct Cast<'a> {
    pub campaign: Uuid,
    pub character: Uuid,
    pub session: Option<Uuid>,
    pub command: Uuid,
    pub source: &'a EntryRef,
    pub release: Uuid,
    pub edition: Edition,
    pub expected: Option<Uuid>,
    pub save_advantage: bool,
    pub duration: Option<Duration>,
}

pub(in crate::platform) async fn replace(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    cast: Cast<'_>,
) -> Result<bool> {
    let owner: Uuid = sqlx::query_scalar(
        "SELECT account_id FROM grimoria.character_sheets
         WHERE campaign_id=$1 AND character_id=$2",
    )
    .bind(cast.campaign)
    .bind(cast.character)
    .fetch_one(&mut **tx)
    .await?;
    if current(tx, cast.campaign, cast.character).await? != cast.expected {
        return Err(stale());
    }
    if let Some(id) = cast.expected {
        finish(
            tx,
            actor,
            End {
                campaign: cast.campaign,
                character: cast.character,
                id,
                session: cast.session,
                command: cast.command,
                reason: "replaced",
                bump_caster: false,
            },
        )
        .await?;
        // A consequence of ending the previous effect can make the caster
        // incapacitated before the replacement concentration starts.
        let state: Value = sqlx::query_scalar(
            "SELECT state FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2",
        )
        .bind(cast.campaign)
        .bind(cast.character)
        .fetch_one(&mut **tx)
        .await?;
        if super::effects::concentration_incapacitated(&state)? {
            return Ok(false);
        }
    }
    pin_reference(
        tx,
        cast.campaign,
        owner,
        cast.character,
        cast.release,
        cast.source,
    )
    .await?;
    let duration = if completion::requires_attestation(tx, cast.release, cast.source).await? {
        None
    } else {
        cast.duration
    };
    sqlx::query(
        "INSERT INTO grimoria.character_concentrations
         (campaign_id,character_id,id,release_id,entry_id,source_revision,edition,save_advantage,duration)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(cast.campaign)
    .bind(cast.character)
    .bind(cast.command)
    .bind(cast.release)
    .bind(&cast.source.entry_id)
    .bind(cast.source.revision)
    .bind(match cast.edition {
        Edition::Classic => "2014",
        Edition::Revised => "2024",
    })
    .bind(cast.save_advantage)
    .bind(duration.map(DbJson))
    .execute(&mut **tx)
    .await?;
    record_event(
        tx,
        cast.campaign,
        actor,
        GameEvent {
            kind: "character.concentration_started",
            session_id: cast.session,
            character_id: Some(cast.character),
            command_id: Some(cast.command),
            before: Value::Null,
            after: json!({"concentrationId": cast.command}),
            disclosure: None,
        },
    )
    .await?;
    Ok(true)
}

pub(super) fn stale() -> Problem {
    Problem::new(
        axum::http::StatusCode::CONFLICT,
        "concentration_changed",
        "La concentrazione è cambiata. Aggiorna la scheda prima di riprovare.",
    )
}

pub(super) async fn projection(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    pins: &[SheetReference],
    can_end: bool,
) -> Result<Value> {
    let row: Option<(Uuid, Uuid, String, i32, String, Option<DbJson<Duration>>)> = sqlx::query_as(
        "SELECT id,release_id,entry_id,source_revision,edition,duration
         FROM grimoria.character_concentrations
         WHERE campaign_id=$1 AND character_id=$2 AND ended_at IS NULL",
    )
    .bind(campaign)
    .bind(character)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((id, release, entry, revision, edition, duration)) = row else {
        return Ok(Value::Null);
    };
    let pin = pins
        .iter()
        .find(|pin| pin.release_id == release && pin.entry_id == entry && pin.revision == revision);
    let mut result = json!({
        "id": id, "edition": edition, "canEnd": can_end,
        "title": pin.map_or("Concentrazione", |pin| pin.name.as_str()),
    });
    if let Some(DbJson(duration)) = duration {
        result["duration"] = duration.view(false);
    }
    if let Some(pin) = pin {
        result["reference"] = json!(EntryRef {
            pack_id: pin.pack_id.clone(),
            pack_version: pin.pack_version.clone(),
            entry_id: pin.entry_id.clone(),
            revision: pin.revision,
        });
    }
    Ok(result)
}

pub(super) async fn targets(tx: &mut Tx<'_>, campaign: Uuid) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar(
        "SELECT jsonb_build_object('id', f.id, 'title',n.summary->>'name',
                  'characterId',c.id,'characterName',c.name)
         FROM grimoria.character_concentrations f
         JOIN grimoria.characters c ON (c.campaign_id,c.id)=(f.campaign_id,f.character_id)
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(f.release_id,f.entry_id,'it') n
         WHERE f.campaign_id=$1 AND f.ended_at IS NULL AND c.status='active'
         ORDER BY c.name,f.id",
    )
    .bind(campaign)
    .fetch_all(&mut **tx)
    .await?)
}

pub(in crate::platform) struct End {
    pub campaign: Uuid,
    pub character: Uuid,
    pub id: Uuid,
    pub session: Option<Uuid>,
    pub command: Uuid,
    pub reason: &'static str,
    /// The caller can already be incrementing the caster revision.
    pub bump_caster: bool,
}

pub(in crate::platform) async fn finish(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    end: End,
) -> Result<Option<Uuid>> {
    let ended: Option<bool> = sqlx::query_scalar(
        "UPDATE grimoria.character_concentrations f SET ended_at=clock_timestamp()
         WHERE f.campaign_id=$1 AND f.character_id=$2 AND f.id=$3 AND f.ended_at IS NULL
         RETURNING EXISTS(SELECT FROM grimoria.catalog_entries e
                          WHERE (e.release_id,e.entry_id,e.revision)=(f.release_id,f.entry_id,f.source_revision)
                          AND e.entry#>'{data,magicSuppression}' IS NOT NULL)",
    )
    .bind(end.campaign)
    .bind(end.character)
    .bind(end.id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(was_suppression) = ended else {
        return Ok(None);
    };

    super::runtime::interrupt_casting_for_focus(
        tx,
        end.campaign,
        end.character,
        end.id,
        end.reason,
    )
    .await?;
    let affected = super::effects::remove_concentration_dependents(
        tx,
        end.campaign,
        end.character,
        end.id,
        end.bump_caster,
        end.reason == "expired",
        was_suppression,
    )
    .await?;
    crate::platform::combat::retire_concentration(tx, actor, &end).await?;
    if was_suppression {
        crate::platform::combat::suppression::retire(tx, actor, &end).await?;
    }
    let owner: Uuid = sqlx::query_scalar(
        "SELECT account_id FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2",
    )
    .bind(end.campaign)
    .bind(end.character)
    .fetch_one(&mut **tx)
    .await?;
    if end.bump_caster
        && !affected
            .iter()
            .any(|(character, _, _)| *character == end.character)
    {
        sqlx::query(
            "UPDATE grimoria.character_sheets SET revision=revision+1, updated_at=clock_timestamp()
             WHERE campaign_id=$1 AND character_id=$2",
        )
        .bind(end.campaign)
        .bind(end.character)
        .execute(&mut **tx)
        .await?;
    }
    let rolls: Vec<Uuid> = sqlx::query_scalar(
        "SELECT roll_id FROM grimoria.concentration_checks
         WHERE campaign_id=$1 AND character_id=$2 AND concentration_id=$3",
    )
    .bind(end.campaign)
    .bind(end.character)
    .bind(end.id)
    .fetch_all(&mut **tx)
    .await?;
    narrative_rolls::retire_run_rolls(tx, end.campaign, owner, end.character, &rolls).await?;
    for (character, _, breaks_concentration) in &affected {
        if *breaks_concentration && let Some(id) = current(tx, end.campaign, *character).await? {
            Box::pin(finish(
                tx,
                actor,
                End {
                    campaign: end.campaign,
                    character: *character,
                    id,
                    session: end.session,
                    command: end.command,
                    reason: "incapacitated",
                    bump_caster: false,
                },
            ))
            .await?;
        }
    }
    let mut recipients = affected
        .into_iter()
        .map(|(_, owner, _)| owner)
        .collect::<Vec<_>>();
    if end.bump_caster {
        recipients.push(owner);
    }
    recipients.sort_unstable();
    recipients.dedup();
    for recipient in recipients {
        changed_for_character(tx, end.campaign, recipient, "character.sheet_changed").await?;
    }
    let event = record_event(
        tx,
        end.campaign,
        actor,
        GameEvent {
            kind: "character.concentration_ended",
            session_id: end.session,
            character_id: Some(end.character),
            command_id: Some(end.command),
            before: json!({"concentrationId":end.id}),
            after: json!({"reason":end.reason}),
            disclosure: None,
        },
    )
    .await?;
    Ok(Some(event))
}

pub(in crate::platform) fn rounds(duration: &Value) -> Option<u32> {
    if duration["kind"] != "timed" {
        return None;
    }
    let count = u32::try_from(duration["amount"].as_u64()?).ok()?;
    let unit = match duration["unit"].as_str()? {
        "round" => 1,
        "minute" => 10,
        "hour" => 600,
        "day" => 14_400,
        "week" => 100_800,
        // A turn is a boundary-relative duration, and calendar years vary.
        _ => return None,
    };
    (count > 0).then(|| count.checked_mul(unit)).flatten()
}

#[derive(sqlx::FromRow)]
struct TimedConcentration {
    id: Uuid,
    character_id: Uuid,
    account_id: Uuid,
    duration: DbJson<Duration>,
}

async fn timed(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    encounter: Uuid,
) -> Result<Vec<TimedConcentration>> {
    Ok(sqlx::query_as(
        "SELECT f.id,f.character_id,s.account_id,f.duration
         FROM grimoria.character_concentrations f
         JOIN grimoria.character_sheets s USING(campaign_id,character_id)
         WHERE f.campaign_id=$1 AND f.ended_at IS NULL AND f.duration->>'encounterId'=$2
         ORDER BY f.character_id",
    )
    .bind(campaign)
    .bind(encounter.to_string())
    .fetch_all(&mut **tx)
    .await?)
}

async fn store_duration(tx: &mut Tx<'_>, campaign: Uuid, row: TimedConcentration) -> Result<()> {
    sqlx::query(
        "UPDATE grimoria.character_concentrations SET duration=$4
         WHERE campaign_id=$1 AND character_id=$2 AND id=$3 AND ended_at IS NULL",
    )
    .bind(campaign)
    .bind(row.character_id)
    .bind(row.id)
    .bind(row.duration)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE grimoria.character_sheets SET revision=revision+1,updated_at=clock_timestamp()
         WHERE campaign_id=$1 AND character_id=$2",
    )
    .bind(campaign)
    .bind(row.character_id)
    .execute(&mut **tx)
    .await?;
    changed_for_character(tx, campaign, row.account_id, "character.sheet_changed").await
}

pub(in crate::platform) struct CombatDuration<'a> {
    pub campaign: Uuid,
    pub encounter: Uuid,
    pub session: Uuid,
    pub command: Uuid,
    pub members: &'a BTreeSet<Uuid>,
    pub boundary: Boundary,
}

pub(in crate::platform) async fn tick(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    context: CombatDuration<'_>,
) -> Result<()> {
    // All automatically attached concentration durations count at the
    // caster's return, independent of the Game Clock.
    if context.boundary != Boundary::Start {
        return Ok(());
    }
    for mut row in timed(tx, context.campaign, context.encounter).await? {
        let duration = &mut row.duration.0;
        let member = duration.anchor_participant_id;
        if !context.members.contains(&member)
            || !duration.matches(context.encounter, member, context.boundary)
        {
            continue;
        }
        if duration.tick(context.encounter, member, context.boundary) {
            finish(
                tx,
                actor,
                End {
                    campaign: context.campaign,
                    character: row.character_id,
                    id: row.id,
                    session: Some(context.session),
                    command: context.command,
                    reason: "expired",
                    bump_caster: true,
                },
            )
            .await?;
        } else {
            store_duration(tx, context.campaign, row).await?;
        }
    }
    Ok(())
}

pub(in crate::platform) async fn suspend(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    encounter: Uuid,
    member: Option<Uuid>,
) -> Result<()> {
    for mut row in timed(tx, campaign, encounter).await? {
        if member.is_none_or(|id| id == row.duration.0.anchor_participant_id)
            && row.duration.0.suspend(encounter)
        {
            store_duration(tx, campaign, row).await?;
        }
    }
    Ok(())
}

pub(in crate::platform) async fn bind_summon_duration(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    id: Uuid,
    encounter: Uuid,
    participant: Uuid,
    caster_turn: bool,
    elapsed_minutes: u32,
) -> Result<()> {
    let mut row: TimedConcentration = sqlx::query_as(
        "SELECT f.id,f.character_id,s.account_id,f.duration
         FROM grimoria.character_concentrations f
         JOIN grimoria.character_sheets s USING(campaign_id,character_id)
         WHERE f.campaign_id=$1 AND f.character_id=$2 AND f.id=$3 AND f.ended_at IS NULL
           AND f.duration IS NOT NULL",
    )
    .bind(campaign)
    .bind(character)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(stale)?;
    if row.duration.0.counting() && row.duration.0.encounter_id != encounter {
        return Err(stale());
    }
    let elapsed = elapsed_minutes.saturating_mul(10);
    let remaining = row.duration.0.rounds_remaining.saturating_sub(elapsed);
    if remaining == 0 {
        return Err(stale());
    }
    if row.duration.0.counting() {
        if elapsed == 0 {
            return Ok(());
        }
        row.duration.0.rounds_remaining = remaining;
    } else {
        use super::effects::timing::Anchor;
        let next = Duration::new(
            encounter,
            participant,
            Some(character),
            Anchor::ActivatorReturn,
            remaining,
        );
        row.duration.0 = if caster_turn {
            next
        } else {
            next.after_current_start()
        };
    }
    store_duration(tx, campaign, row).await
}

pub(super) async fn resume(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    id: Uuid,
    combat: &crate::platform::combat::AbilityCombat,
) -> Result<()> {
    let duration: Option<DbJson<Duration>> = sqlx::query_scalar(
        "SELECT duration FROM grimoria.character_concentrations
         WHERE campaign_id=$1 AND character_id=$2 AND id=$3 AND ended_at IS NULL",
    )
    .bind(campaign)
    .bind(character)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .flatten();
    let remaining = duration
        .filter(|duration| !duration.0.counting())
        .map(|duration| duration.0.rounds_remaining)
        .ok_or_else(stale)?;
    let next = combat.duration(character, remaining);
    if !next.counting() {
        return Err(Problem::conflict(
            "Avvia il turno del personaggio per riprendere la concentrazione.",
        ));
    }
    let account_id = sqlx::query_scalar(
        "SELECT account_id FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?;
    store_duration(
        tx,
        campaign,
        TimedConcentration {
            id,
            character_id: character,
            account_id,
            duration: DbJson(next),
        },
    )
    .await
}
