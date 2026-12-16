use super::*;
use grimoria_compendium::magic::Edition;

pub(super) const CAST_BLOCKED: &str = "Una zona di soppressione magica impedisce il lancio.";

pub(super) fn validate_completion(state: &Value) -> Result<()> {
    if crate::platform::game::effects::suppression::blocks_casting(state)? {
        return Err(Problem::conflict(CAST_BLOCKED));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    Ordinary,
    Delayed,
    Failed,
}

pub(super) fn resolve(check: &Value, die: Option<u8>) -> Result<Outcome> {
    if check.is_null() {
        return if die.is_none() {
            Ok(Outcome::Ordinary)
        } else {
            Err(Problem::bad("Il lancio non richiede questo dado."))
        };
    }
    let sides = check["sides"].as_u64().ok_or_else(Problem::internal)?;
    let value = die
        .filter(|d| *d > 0 && u64::from(*d) <= sides)
        .ok_or_else(|| Problem::bad("Comunica il valore naturale del dado richiesto."))?;
    Ok(match check["outcome"].as_str() {
        Some("delay") if value >= 11 => Outcome::Delayed,
        Some("failure") if value == 1 => Outcome::Failed,
        _ => Outcome::Ordinary,
    })
}

pub(super) fn restriction(
    classic: bool,
    revised: bool,
    option: &OptionView,
    concentration: Option<Uuid>,
) -> Value {
    let old = classic && option.turn_pool() == Some("action") && option.casting_time["amount"] == 1;
    let new = revised && option.components["somatic"] == true;
    // The acquired edition resolves a collision between alternate revisions.
    if new && (!old || option.edition == Edition::Revised) {
        json!({"sides":4,"outcome":"failure","mayReplaceConcentration":false})
    } else if old {
        json!({"sides":20,"outcome":"delay","mayReplaceConcentration":concentration.is_some() && !option.concentration})
    } else {
        Value::Null
    }
}

pub(super) async fn finish(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    campaign: Uuid,
    sheet: &LockedSheet,
    session: Option<Uuid>,
    command: Uuid,
    preview: &mut Value,
    mut combat: Option<&mut AbilityCombat>,
    abandon: bool,
    attested: bool,
    recorded: Option<Uuid>,
) -> Result<&'static str> {
    let character = sheet.character_id;
    let id = preview["concentrationAfter"]
        .as_str()
        .and_then(|v| Uuid::parse_str(v).ok())
        .ok_or_else(stale)?;
    let held = concentration::current(tx, campaign, character).await? == Some(id);
    if !held || abandon {
        if held {
            concentration::finish(
                tx,
                actor,
                concentration::End {
                    campaign,
                    character,
                    id,
                    session,
                    command,
                    reason: "interrupted",
                    bump_caster: true,
                },
            )
            .await?;
        }
        return Ok("interrupted");
    }
    validate_completion(&sheet.state)?;
    if let Some(window) = combat.as_deref_mut() {
        let (encounter, round) = window.own_cast_round().ok_or_else(stale)?;
        if preview["delayedAt"]["encounterId"] != encounter.to_string()
            || preview["delayedAt"]["round"]
                .as_i64()
                .is_none_or(|r| r + 1 != i64::from(round))
        {
            return Err(Problem::conflict(
                "Completa il lancio nel turno successivo del personaggio.",
            ));
        }
        window
            .spell_payment(tx, campaign, actor, "action", recorded, true)
            .await?;
    } else if !preview["delayedAt"].is_null() || !attested || recorded.is_some() {
        return Err(Problem::conflict(
            "Verifica il turno e l’azione richiesti per completare il lancio.",
        ));
    }
    preview["completionBoundary"] = combat.as_ref().and_then(|c| c.casting_boundary()).map_or(
        Value::Null,
        |(encounter, turn)| json!({"encounterId":encounter,"turnNumber":turn}),
    );
    if preview["option"]["concentration"] == true {
        let rounds = concentration::rounds(&preview["option"]["duration"]);
        let duration = rounds.map(|r| {
            combat.as_ref().map_or_else(
                || Duration::unanchored(character, r),
                |c| c.duration(character, r),
            )
        });
        concentration::set_duration(tx, campaign, character, id, duration, None).await?;
    } else {
        concentration::finish(
            tx,
            actor,
            concentration::End {
                campaign,
                character,
                id,
                session,
                command,
                reason: "castingCompleted",
                bump_caster: true,
            },
        )
        .await?;
        preview["concentrationAfter"] = Value::Null;
    }
    Ok(if preview["openReactionAfterDelay"] == true {
        "announced"
    } else {
        "confirmed"
    })
}
