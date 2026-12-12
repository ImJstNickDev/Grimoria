//! A long casting can be recorded from the first action or attested after play.
use super::*;
use grimoria_compendium::magic::TurnCast;

pub(super) async fn begin(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    mut combat: Option<&mut AbilityCombat>,
    intent: Uuid,
    session: Option<Uuid>,
    command: Uuid,
    selection: &Selection,
    plan: &preview::Preview,
    replace: bool,
    snapshot: &mut Value,
) -> Result<&'static str> {
    if plan.view["longCasting"]["canBegin"] != true || plan.concentration.is_some() && !replace {
        return Err(Problem::conflict(
            "Controlla i requisiti e conferma l’eventuale sostituzione della concentrazione.",
        ));
    }
    let initial_turn = if let Some(window) = combat.as_deref_mut() {
        let own = window.own_cast_round().ok_or_else(stale)?;
        let pool = preview::selected_pool(&plan.option, selection)?.ok_or_else(stale)?;
        window
            .spell_payment(tx, campaign, actor, pool, selection.recorded_action, true)
            .await?;
        Some(own)
    } else {
        None
    };
    let started = concentration::replace(
        tx,
        actor,
        concentration::Cast {
            campaign,
            character: sheet.character_id,
            session,
            command,
            source: &selection.spell,
            release: plan.release,
            edition: plan.core_edition,
            expected: plan.concentration,
            save_advantage: false,
            duration: None,
        },
    )
    .await?;
    sqlx::query("UPDATE grimoria.magic_casts SET spell_release_id=$2 WHERE id=$1")
        .bind(intent)
        .bind(plan.release)
        .execute(&mut **tx)
        .await?;
    sheet.revision = save(tx, campaign, sheet.character_id, None, None).await?;
    snapshot["concentrationAfter"] = json!(started.then_some(command));
    snapshot["longCastStartTurn"] = json!(initial_turn);
    snapshot["payments"] = json!([]);
    if !started {
        snapshot["interruptionReason"] = json!("incapacitatedOnReplacement");
    }
    Ok(if started { "casting" } else { "interrupted" })
}

pub(super) async fn finish(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &mut LockedSheet,
    mut combat: Option<&mut AbilityCombat>,
    session: Option<Uuid>,
    command: Uuid,
    intent: Uuid,
    selection: &Selection,
    elapsed: bool,
    abandon: bool,
    recorded: Option<Uuid>,
    created_material: Option<&CreatedMaterialSelection>,
    snapshot: &mut Value,
) -> Result<(&'static str, Option<(Uuid, i32, TurnCast)>)> {
    let character = sheet.character_id;
    let held = snapshot["concentrationAfter"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(stale)?;
    if concentration::current(tx, campaign, character).await? != Some(held) {
        snapshot["concentrationAfter"] = Value::Null;
        return Ok(("interrupted", None));
    }
    if abandon {
        if created_material.is_some() {
            return Err(Problem::bad(
                "Il lancio abbandonato non usa una componente al completamento.",
            ));
        }
        concentration::finish(
            tx,
            actor,
            concentration::End {
                campaign,
                character,
                id: held,
                session,
                command,
                reason: "castingAbandoned",
                bump_caster: true,
            },
        )
        .await?;
        snapshot["concentrationAfter"] = Value::Null;
        sheet.revision = sqlx::query_scalar(
            "SELECT revision FROM grimoria.character_sheets WHERE character_id=$1",
        )
        .bind(character)
        .fetch_one(&mut **tx)
        .await?;
        return Ok(("interrupted", None));
    }
    if !elapsed {
        return Err(Problem::conflict(
            "Attesta la durata, le azioni richieste e il mantenimento della concentrazione.",
        ));
    }
    if combat.is_none() && recorded.is_some() {
        return Err(stale());
    }
    let mut choice = created_material.map_or_else(
        || selection.clone(),
        |material| {
            selection
                .with_created_material(material, snapshot["option"]["requiredFocus"].is_object())
        },
    );
    choice.attestations.casting_time = true;
    choice.attestations.ritual_time = true;
    choice.recorded_action = recorded;
    choice.turn_pool = None;
    let plan =
        preview::evaluate(tx, campaign, actor, sheet, combat.as_deref_mut(), &choice).await?;
    if !plan.ready || plan.view["longCasting"].is_null() {
        return Err(stale());
    }
    let final_boundary = combat.as_ref().and_then(|w| w.casting_boundary());
    let (mut ledger, private) =
        payment::apply(tx, campaign, actor, sheet, None, &choice, &plan).await?;
    if !plan.fails_with_created_material {
        target_usage::record(tx, intent, plan.target_check.as_ref()).await?;
    }
    if let Some(window) = combat.as_deref_mut() {
        let turn = window.own_cast_round().ok_or_else(stale)?;
        if snapshot["longCastStartTurn"] == json!(turn) {
            return Err(Problem::conflict(
                "Il tempo richiesto supera il turno di inizio.",
            ));
        }
        let pool = preview::selected_pool(&plan.option, &choice)?.ok_or_else(stale)?;
        let action = window
            .spell_payment(tx, campaign, actor, pool, recorded, true)
            .await?;
        ledger
            .as_array_mut()
            .ok_or_else(Problem::internal)?
            .push(json!({"kind":"turn","payment":action}));
    }
    sheet.revision = save(
        tx,
        campaign,
        character,
        Some(&sheet.state),
        private.as_ref(),
    )
    .await?;
    let keeps_focus = plan.option.concentration && !plan.fails_with_created_material;
    if keeps_focus {
        let duration = concentration::rounds(&plan.option.duration).map(|rounds| {
            combat.as_ref().map_or_else(
                || Duration::unanchored(character, rounds),
                |window| window.duration(character, rounds),
            )
        });
        concentration::set_duration(
            tx,
            campaign,
            character,
            held,
            duration,
            Some(plan.save_advantage),
        )
        .await?;
    } else {
        concentration::finish(
            tx,
            actor,
            concentration::End {
                campaign,
                character,
                id: held,
                command,
                session,
                reason: if plan.fails_with_created_material {
                    "castingFailed"
                } else {
                    "castingCompleted"
                },
                bump_caster: false,
            },
        )
        .await?;
    }
    *snapshot = plan.view;
    snapshot["payments"] = ledger;
    snapshot["completionBoundary"] = json!(
        final_boundary.map(|(encounter, turn)| json!({"encounterId":encounter,"turnNumber":turn}))
    );
    snapshot["concentrationAfter"] = json!(keeps_focus.then_some(held));
    if plan.fails_with_created_material {
        snapshot["interruptionReason"] = json!("createdMaterial");
        return Ok(("interrupted", plan.turn));
    }
    Ok(("confirmed", plan.turn))
}

pub(in crate::platform::game) async fn interrupt_casting_for_focus(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    focus: Uuid,
    reason: &str,
) -> Result<()> {
    if matches!(
        reason,
        "castingCompleted" | "castingAbandoned" | "interrupted"
    ) {
        return Ok(());
    }
    let affected = sqlx::query("UPDATE grimoria.magic_casts SET status='interrupted',revision=revision+1,updated_at=clock_timestamp(),
        preview=preview || jsonb_build_object('interruptionReason','concentrationLost','concentrationAfter',null)
        WHERE campaign_id=$1 AND character_id=$2 AND status IN ('casting','delayed') AND preview->>'concentrationAfter'=$3")
        .bind(campaign).bind(character).bind(focus.to_string()).execute(&mut **tx).await?;
    if affected.rows_affected() > 0 {
        let owner: Uuid =
            sqlx::query_scalar("SELECT account_id FROM grimoria.characters WHERE id=$1")
                .bind(character)
                .fetch_one(&mut **tx)
                .await?;
        changed_for_character(tx, campaign, owner, "magic.changed").await?;
    }
    Ok(())
}
