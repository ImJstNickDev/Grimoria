#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn damage_difficulty_is_floored_and_revision_controls_the_upper_bound() {
        for (edition, damage, expected) in [
            ("2014", 1, 10),
            ("2014", 45, 22),
            ("2014", 87, 43),
            ("2024", 87, 30),
            ("2024", 0, 10),
        ] {
            assert_eq!(damage_dc(edition, damage), expected);
        }
    }
}

use std::collections::BTreeSet;

use grimoria_compendium::{
    builder::{EntryRef, ModifierOperation},
    hit_points::Mode,
};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::{End, GameActor, Result, Tx, current, finish, lock};
use crate::platform::{
    Problem, builder,
    game::{
        effects::{BonusDie, CheckScope, bonus_dice},
        live_session,
    },
    narrative_rolls,
};

pub(in crate::platform) fn damage_dc(edition: &str, damage: u64) -> i32 {
    let difficulty = (damage / 2).max(10);
    if edition == "2024" {
        difficulty.min(30) as i32
    } else {
        i32::try_from(difficulty).unwrap_or(i32::MAX)
    }
}

pub(in crate::platform) struct Damage {
    pub campaign: Uuid,
    pub character: Uuid,
    pub session: Option<Uuid>,
    pub command: Uuid,
    pub total: u64,
    pub incapacitated: bool,
    pub mode: Mode,
}

#[derive(Clone, Copy)]
enum Trigger {
    Damage,
    Environment,
}

pub(in crate::platform) struct Environment {
    pub campaign: Uuid,
    pub character: Uuid,
    pub session: Option<Uuid>,
    pub command: Uuid,
    pub concentration: Uuid,
    pub difficulty: i32,
}

struct Check {
    campaign: Uuid,
    character: Uuid,
    session: Option<Uuid>,
    command: Uuid,
    concentration: Uuid,
    difficulty: i32,
    mode: Mode,
    source_advantage: bool,
    trigger: Trigger,
}

pub(in crate::platform) async fn request_environment(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    input: Environment,
) -> Result<Uuid> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    if input.difficulty <= 0 {
        return Err(Problem::bad(
            "Indica una CD positiva per il tiro ambientale.",
        ));
    }
    let (source_advantage, mode): (bool, Option<sqlx::types::Json<super::super::hp::Rules>>) =
        sqlx::query_as(
            "SELECT c.save_advantage,r.configuration FROM grimoria.character_concentrations c
         LEFT JOIN grimoria.character_hp_rules r USING(campaign_id,character_id)
         WHERE (c.campaign_id,c.character_id,c.id)=($1,$2,$3) AND c.ended_at IS NULL",
        )
        .bind(input.campaign)
        .bind(input.character)
        .bind(input.concentration)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(super::stale)?;
    request(
        tx,
        actor,
        Check {
            campaign: input.campaign,
            character: input.character,
            session: input.session,
            command: input.command,
            concentration: input.concentration,
            difficulty: input.difficulty,
            mode: mode.map(|value| value.0.mode).unwrap_or_default(),
            source_advantage,
            trigger: Trigger::Environment,
        },
    )
    .await?
    .ok_or_else(|| Problem::conflict("Il destinatario del tiro deve appartenere alla campagna."))
}

pub(in crate::platform) async fn after_hit_points(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    damage: Damage,
) -> Result<()> {
    if damage.total == 0 && !damage.incapacitated {
        return Ok(());
    }
    let Some((id, edition, save_advantage)): Option<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT id,edition,save_advantage FROM grimoria.character_concentrations
         WHERE campaign_id=$1 AND character_id=$2 AND ended_at IS NULL",
    )
    .bind(damage.campaign)
    .bind(damage.character)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(());
    };
    if damage.incapacitated {
        finish(
            tx,
            actor,
            End {
                campaign: damage.campaign,
                character: damage.character,
                id,
                session: damage.session,
                command: damage.command,
                reason: "incapacitated",
                bump_caster: false,
            },
        )
        .await?;
        return Ok(());
    }
    request(
        tx,
        actor,
        Check {
            campaign: damage.campaign,
            character: damage.character,
            session: damage.session,
            command: damage.command,
            concentration: id,
            difficulty: damage_dc(&edition, damage.total),
            mode: damage.mode,
            source_advantage: save_advantage,
            trigger: Trigger::Damage,
        },
    )
    .await?;
    Ok(())
}

async fn request(tx: &mut Tx<'_>, actor: &GameActor, check: Check) -> Result<Option<Uuid>> {
    let Some(facts) = facts(tx, &check).await? else {
        return Ok(None);
    };
    let Some(roll) = narrative_rolls::request_concentration(
        tx,
        actor,
        narrative_rolls::ConcentrationRoll {
            campaign: check.campaign,
            character: check.character,
            session: check.session,
            dc: check.difficulty,
            modifier: facts.modifier,
            mode: facts.mode,
            bonus_dice: facts.bonus_dice,
        },
    )
    .await?
    else {
        return Ok(None);
    };
    sqlx::query(
        "INSERT INTO grimoria.concentration_checks
         (campaign_id,character_id,concentration_id,roll_id,trigger_command_id,resolution_mode,trigger)
         VALUES($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(check.campaign)
    .bind(check.character)
    .bind(check.concentration)
    .bind(roll)
    .bind(check.command)
    .bind(match check.mode {
        Mode::Automatic => "automatic",
        Mode::Assisted => "assisted",
        Mode::Manual => "manual",
    })
    .bind(match check.trigger { Trigger::Damage => "damage", Trigger::Environment => "environment" })
    .execute(&mut **tx)
    .await?;
    Ok(Some(roll))
}

pub(in crate::platform) use Damage as ConcentrationDamage;

pub(in crate::platform) async fn restrict_pending(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    mode: Mode,
) -> Result<()> {
    let mode = match mode {
        Mode::Automatic => return Ok(()),
        Mode::Assisted => "assisted",
        Mode::Manual => "manual",
    };
    sqlx::query(
        "UPDATE grimoria.concentration_checks q SET resolution_mode=$3
         FROM grimoria.narrative_roll_targets t
         JOIN grimoria.narrative_rolls r ON (t.campaign_id,t.roll_id)=(r.campaign_id,r.id)
         JOIN grimoria.character_concentrations focus ON
              (focus.campaign_id,focus.character_id)=(t.campaign_id,t.character_id)
         WHERE (q.campaign_id,q.character_id)=($1,$2)
           AND (t.roll_id,t.character_id)=(q.roll_id,q.character_id)
           AND focus.id=q.concentration_id AND focus.ended_at IS NULL
           AND q.outcome IS NULL AND t.status IN ('pending','answered')
           AND r.session_id IS NOT DISTINCT FROM (
                SELECT id FROM grimoria.game_sessions WHERE campaign_id=$1 AND ended_at IS NULL)
           AND (q.resolution_mode='automatic' OR (q.resolution_mode='assisted' AND $3='manual'))",
    )
    .bind(campaign)
    .bind(character)
    .bind(mode)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

struct SaveFacts {
    modifier: Option<f64>,
    mode: &'static str,
    bonus_dice: Vec<BonusDie>,
}

async fn facts(tx: &mut Tx<'_>, check: &Check) -> Result<Option<SaveFacts>> {
    let (campaign, character) = (check.campaign, check.character);
    let (owner, mode, build, state, report): (Uuid, String, Value, Value, Option<Value>) =
        sqlx::query_as(
            "SELECT account_id,mode,build,state,evaluation
             FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2",
        )
        .bind(campaign)
        .bind(character)
        .fetch_one(&mut **tx)
        .await?;
    let pins = builder::storage::sheet_references(tx, campaign, owner, false, character).await?;
    let acquired: BTreeSet<EntryRef> = report
        .as_ref()
        .and_then(|value| value["grants"].as_array())
        .into_iter()
        .flatten()
        .filter(|grant| grant["benefit"]["kind"] == "entry")
        .filter_map(|grant| serde_json::from_value(grant["benefit"]["entry"].clone()).ok())
        .collect();
    let mut advantage = check.source_advantage;
    let (releases, entries): (Vec<_>, Vec<_>) = pins
        .iter()
        .filter(|pin| matches!(pin.kind.as_str(), "feature" | "trait" | "feat" | "option"))
        .filter(|pin| {
            acquired.contains(&EntryRef {
                pack_id: pin.pack_id.clone(),
                pack_version: pin.pack_version.clone(),
                entry_id: pin.entry_id.clone(),
                revision: pin.revision,
            })
        })
        .map(|pin| (pin.release_id, pin.entry_id.as_str()))
        .unzip();
    if !entries.is_empty() {
        let (maintained, passive_advantage): (bool, bool) =
            sqlx::query_as(include_str!("passive_checks.sql"))
                .bind(releases)
                .bind(entries)
                .bind(campaign)
                .bind(character)
                .bind(check.concentration)
                .bind(matches!(check.trigger, Trigger::Damage))
                .bind(grimoria_compendium::legacy::focused_casting_pins())
                .fetch_one(&mut **tx)
                .await?;
        if maintained {
            return Ok(None);
        }
        advantage |= passive_advantage;
    }
    let mut stats =
        builder::runtime_statistics::project(&mode, &build, &state, report.as_ref(), &pins);
    super::super::effects::apply_statistics(&mut stats, &state, &pins)?;
    let base = stats.values.get("saving-throw.con");
    let situational = stats.values.get("save.concentration");
    let (effects_advantage, mut disadvantage) =
        super::super::effects::roll_condition_modes(&state, "saving-throw.con")?;
    advantage |= effects_advantage;
    for change in base
        .into_iter()
        .chain(situational)
        .flat_map(|stat| &stat.contributions)
    {
        if change.applied {
            advantage |= change.operation == ModifierOperation::Advantage;
            disadvantage |= change.operation == ModifierOperation::Disadvantage;
        }
    }
    let modifier = base
        .filter(|_| !stats.unverified_checks.contains("saving-throw.con"))
        .map(|value| value.value + situational.map_or(0.0, |bonus| bonus.value));
    Ok(Some(SaveFacts {
        modifier,
        bonus_dice: bonus_dice(&state, CheckScope::Concentration)?,
        mode: match (advantage, disadvantage) {
            (true, false) => "advantage",
            (false, true) => "disadvantage",
            _ => "normal",
        },
    }))
}

/// Take the same lock as damage and termination before taking the roll row.
pub(in crate::platform) async fn lock_roll(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    roll: Uuid,
    character: Uuid,
) -> Result<bool> {
    let concentration: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.concentration_checks
         WHERE campaign_id=$1 AND roll_id=$2 AND character_id=$3)",
    )
    .bind(campaign)
    .bind(roll)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?;
    if concentration {
        lock(tx, campaign).await?;
    }
    Ok(concentration)
}

#[derive(Clone, Copy, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) enum Decision {
    Retained,
    Lost,
}

pub(in crate::platform) struct RollResult {
    pub campaign: Uuid,
    pub roll: Uuid,
    pub character: Uuid,
    pub command: Uuid,
    pub total: Option<i32>,
    pub decision: Option<Decision>,
    pub was_answered: bool,
}

pub(in crate::platform) async fn apply_roll(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    answer: RollResult,
) -> Result<()> {
    let (id, mode, difficulty, session): (Uuid, String, i32, Option<Uuid>) = sqlx::query_as(
        "SELECT c.concentration_id,c.resolution_mode,r.dc,r.session_id
         FROM grimoria.concentration_checks c
         JOIN grimoria.narrative_rolls r ON (r.campaign_id,r.id)=(c.campaign_id,c.roll_id)
         WHERE c.campaign_id=$1 AND c.roll_id=$2 AND c.character_id=$3",
    )
    .bind(answer.campaign)
    .bind(answer.roll)
    .bind(answer.character)
    .fetch_one(&mut **tx)
    .await?;
    let active = current(tx, answer.campaign, answer.character).await? == Some(id);
    let same_session = live_session(tx, answer.campaign).await? == session;
    if !active || !same_session {
        // Il Dungeon Master may correct the historical total, but a historical
        // change never affects a replacement cast or resurrects ended effects.
        return if actor.is_dm
            && answer.was_answered
            && answer.decision.is_none()
            && answer.total.is_some()
        {
            Ok(())
        } else {
            Err(super::stale())
        };
    }
    let decision = answer.decision.or_else(|| match answer.total {
        None => Some(Decision::Retained), // Il Dungeon Master dismisses the check.
        Some(total) if mode == "automatic" => Some(if total >= difficulty {
            Decision::Retained
        } else {
            Decision::Lost
        }),
        Some(_) => None,
    });
    let outcome = decision.map(|decision| match decision {
        Decision::Retained => "retained",
        Decision::Lost => "lost",
    });
    sqlx::query(
        "UPDATE grimoria.concentration_checks SET outcome=$3 WHERE roll_id=$1 AND character_id=$2",
    )
    .bind(answer.roll)
    .bind(answer.character)
    .bind(outcome)
    .execute(&mut **tx)
    .await?;
    if matches!(decision, Some(Decision::Lost)) {
        finish(
            tx,
            actor,
            End {
                campaign: answer.campaign,
                character: answer.character,
                id,
                session,
                command: answer.command,
                reason: "failedSave",
                bump_caster: true,
            },
        )
        .await?;
    }
    Ok(())
}
