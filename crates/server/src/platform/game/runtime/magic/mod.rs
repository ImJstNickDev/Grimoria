//! Casting coordinates existing domain commands. A draft holds no resource locks.
mod alternatives;
mod attack_defense;
mod checks;
mod components;
mod consequences;
mod damage;
mod health;
mod identification;
pub(in crate::platform) use health::{CastResultLink, HealthDecision, HealthRecipient};
mod long_cast;
mod materials;
mod metamagic;
pub(in crate::platform::game) use long_cast::interrupt_casting_for_focus;
mod model;
mod payment;
mod preview;
mod reactions;
mod recipients;
pub(in crate::platform) mod recognition;
mod reports;
mod saving_throw;
pub(super) mod sentient;
mod sources;
mod target_usage;
pub(super) use sources::has_nonitem_spell;

use super::*;
use crate::platform::{
    combat::{AbilityCombat, AbilityTurn},
    game::{concentration, effects::timing::Duration, inventory, live_session},
};
use axum::routing::post;
use model::*;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/magic",
            get(character_casts),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/magic/options",
            post(options),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/magic/preview",
            post(preview),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/magic/commands",
            post(command),
        )
        .merge(reactions::routes())
        .merge(recognition::routes())
        .merge(consequences::routes())
        .merge(health::routes())
        .merge(sentient::routes())
        .merge(attack_defense::routes())
        .merge(reports::routes())
        .route("/api/v1/campaigns/{campaign}/magic", get(dm_casts))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpellInput {
    spell: EntryRef,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewInput {
    selection: Selection,
}

async fn context<'a>(
    pool: &'a PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
) -> Result<(Tx<'a>, GameActor)> {
    let (mut tx, actor) = begin_mechanics(pool, headers, campaign).await?;
    require_module_tx(&mut tx, campaign, "character-builder").await?;
    Ok((tx, actor))
}

async fn options(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<SpellInput>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    let combat = AbilityCombat::read(&mut tx, campaign, character, &actor, false).await?;
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, false).await?;
    let access = sheet.playable(&mut tx).await?;
    let rights = policy::effective(&mut tx, campaign, &actor, &access).await?;
    let opts = sources::options(
        &mut tx,
        campaign,
        &actor,
        &sheet,
        &input.spell,
        combat.as_ref(),
    )
    .await?;
    let current = concentration::current(&mut tx, campaign, character).await?;
    let mut view = json!({"revision":sheet.revision,"sessionId":rights.session_id,"membershipEpoch":actor.membership_epoch,
        "expectedTurn":combat.as_ref().map(AbilityCombat::turn),"concentrationId":current,
        "inBeastForm":matches!(opts.form, crate::platform::game::transformation::CastingForm::AcquiredBeast(_)),
        "options":opts.rows,"targets":opts.targets,"materials":opts.materials,"materialPartItems":opts.material_part_items,"requiresInventoryMaterial":opts.materials_required,"metamagic":opts.metamagic,"canCast":rights.runtime[&RuntimeAction::ActivateAbility]});
    if identification::enabled(&opts.data) {
        view["spellIdentification"] = Value::Bool(true);
    }
    if let Some(variants) = opts.summon_variants {
        view["summonVariants"] = json!(variants);
    }
    tx.commit().await?;
    Ok(Json(view))
}

async fn preview(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<PreviewInput>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    let mut combat = AbilityCombat::read(&mut tx, campaign, character, &actor, false).await?;
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, false).await?;
    let outcome = preview::evaluate(
        &mut tx,
        campaign,
        &actor,
        &sheet,
        combat.as_mut(),
        &input.selection,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(outcome.view))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Command {
    protocol_version: u32,
    command_id: Uuid,
    expected_revision: i32,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_membership_epoch: Uuid,
    operation: CastCommand,
}
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum CastCommand {
    Prepare {
        selection: Box<Selection>,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        expected_turn: Option<AbilityTurn>,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        expected_concentration_id: Option<Uuid>,
    },
    Cancel {
        intent_id: Uuid,
        intent_revision: i32,
    },
    Announce {
        intent_id: Uuid,
        intent_revision: i32,
        #[serde(default)]
        replace_concentration: bool,
        casting_die: Option<u8>,
    },
    Confirm {
        intent_id: Uuid,
        intent_revision: i32,
        #[serde(default)]
        replace_concentration: bool,
        casting_die: Option<u8>,
        #[serde(default, skip_serializing_if = "identification::unattested")]
        contact_throughout: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        created_material: Option<CreatedMaterialSelection>,
    },
    BeginLongCast {
        intent_id: Uuid,
        intent_revision: i32,
        #[serde(default)]
        replace_concentration: bool,
    },
    FinishLongCast {
        intent_id: Uuid,
        intent_revision: i32,
        abandon: bool,
        elapsed_attested: bool,
        recorded_action: Option<Uuid>,
        #[serde(default, skip_serializing_if = "identification::unattested")]
        contact_throughout: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        created_material: Option<CreatedMaterialSelection>,
    },
    FinishDelayed {
        intent_id: Uuid,
        intent_revision: i32,
        abandon: bool,
        next_turn_attested: bool,
        recorded_action: Option<Uuid>,
        #[serde(default, skip_serializing_if = "identification::unattested")]
        contact_throughout: bool,
    },
    Report {
        #[serde(skip_serializing_if = "Option::is_none")]
        save_receipt: Option<reports::SaveReceipt>,
        target_index: Option<usize>,
        result_kind: Option<String>,
        final_result: Option<bool>,
        intent_id: Uuid,
        intent_revision: i32,
        total: i32,
        #[serde(default)]
        dice: Vec<grimoria_compendium::magic::PhysicalDie>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        damage_components: Vec<damage::ComponentResult>,
        #[serde(default)]
        missed: bool,
    },
    SettleMaterial {
        intent_id: Uuid,
        intent_revision: i32,
        event_attested: bool,
    },
    Reroll {
        intent_id: Uuid,
        intent_revision: i32,
        result_index: usize,
        metamagic: EntryRef,
        replacements: Vec<reports::Replacement>,
        final_result: Option<bool>,
    },
}
impl CastCommand {
    fn event(&self) -> &'static str {
        match self {
            Self::Prepare { .. } => "magic.prepared",
            Self::Announce { .. } => "magic.announced",
            Self::Cancel { .. } => "magic.cancelled",
            Self::Confirm { .. } => "magic.confirmed",
            Self::BeginLongCast { .. } => "magic.long_cast_started",
            Self::FinishLongCast { .. } => "magic.long_cast_finished",
            Self::FinishDelayed { .. } => "magic.delayed_cast_resolved",
            Self::Report { .. } => "magic.reported",
            Self::SettleMaterial { .. } => "magic.material_settled",
            Self::Reroll { .. } => "magic.rerolled",
        }
    }
}

#[derive(sqlx::FromRow)]
struct Draft {
    status: String,
    revision: i32,
    selection: DbJson<Selection>,
    preview: Value,
    session_id: Option<Uuid>,
    membership_epoch: Uuid,
    result: Option<Value>,
    encounter_id: Option<Uuid>,
    turn_number: Option<i32>,
}

async fn command(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Command>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    let kind = input.operation.event();
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if matches!(
        input.operation,
        CastCommand::Confirm { .. }
            | CastCommand::Announce { .. }
            | CastCommand::BeginLongCast { .. }
            | CastCommand::FinishLongCast { .. }
            | CastCommand::FinishDelayed { .. }
    ) {
        concentration::lock(&mut tx, campaign).await?;
        inventory::lock_campaign(&mut tx, campaign, false).await?;
    }
    if actor.is_dm
        && matches!(
            input.operation,
            CastCommand::Report {
                save_receipt: Some(_),
                ..
            }
        )
    {
        concentration::lock(&mut tx, campaign).await?;
    }
    let mut combat = AbilityCombat::read(
        &mut tx,
        campaign,
        character,
        &actor,
        matches!(
            input.operation,
            CastCommand::Confirm { .. }
                | CastCommand::Announce { .. }
                | CastCommand::BeginLongCast { .. }
                | CastCommand::FinishLongCast { .. }
                | CastCommand::FinishDelayed { .. }
        ),
    )
    .await?;
    let (mut sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, true).await?;
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let access = sheet.playable(&mut tx).await?;
    let session = policy::authorize(
        &mut tx,
        campaign,
        &actor,
        &access,
        policy::Action::Runtime(RuntimeAction::ActivateAbility),
        input.expected_session_id,
    )
    .await?;
    if let Some(receipt) =
        reserve(&mut tx, campaign, &actor, &meta, kind, &(character, &input)).await?
    {
        tx.commit().await?;
        return Ok(Json(receipt));
    }
    let epoch = owner_epoch(&mut tx, campaign, &sheet).await?;
    let (id, revision, status) = match &input.operation {
        CastCommand::Prepare {
            selection,
            expected_turn,
            expected_concentration_id,
        } => {
            if sheet.revision != input.expected_revision
                || combat.as_ref().map(AbilityCombat::turn) != *expected_turn
            {
                return Err(stale());
            }
            let plan = preview::evaluate(
                &mut tx,
                campaign,
                &actor,
                &sheet,
                combat.as_mut(),
                selection,
            )
            .await?;
            if (plan.option.concentration
                || plan.view["longCasting"].is_object()
                || plan.view["castingCheck"]["mayReplaceConcentration"] == true)
                && plan.concentration != *expected_concentration_id
            {
                return Err(stale());
            }
            let boundary = combat.as_ref().and_then(AbilityCombat::casting_boundary);
            let id = Uuid::new_v4();
            sqlx::query("INSERT INTO grimoria.magic_casts(id,campaign_id,character_id,session_id,membership_epoch,status,selection,preview,encounter_id,turn_number) VALUES($1,$2,$3,$4,$5,'prepared',$6,$7,$8,$9)")
                .bind(id).bind(campaign).bind(character).bind(session).bind(epoch).bind(DbJson(selection)).bind(plan.view).bind(boundary.map(|t|t.0)).bind(boundary.map(|t|t.1)).execute(&mut *tx).await?;
            (id, 1, "prepared")
        }
        CastCommand::Confirm {
            intent_id,
            intent_revision,
            ..
        }
        | CastCommand::Announce {
            intent_id,
            intent_revision,
            ..
        }
        | CastCommand::Cancel {
            intent_id,
            intent_revision,
        }
        | CastCommand::BeginLongCast {
            intent_id,
            intent_revision,
            ..
        }
        | CastCommand::FinishLongCast {
            intent_id,
            intent_revision,
            ..
        }
        | CastCommand::FinishDelayed {
            intent_id,
            intent_revision,
            ..
        }
        | CastCommand::Reroll {
            intent_id,
            intent_revision,
            ..
        }
        | CastCommand::SettleMaterial {
            intent_id,
            intent_revision,
            ..
        }
        | CastCommand::Report {
            intent_id,
            intent_revision,
            ..
        } => {
            let row:Draft=sqlx::query_as("SELECT status,revision,selection,preview,session_id,membership_epoch,result,encounter_id,turn_number FROM grimoria.magic_casts WHERE campaign_id=$1 AND character_id=$2 AND id=$3 AND NOT preview ? 'sentientCasting' FOR UPDATE")
                .bind(campaign).bind(character).bind(intent_id).fetch_optional(&mut *tx).await?.ok_or_else(Problem::missing)?;
            if (row.session_id != session
                && !matches!(input.operation, CastCommand::SettleMaterial { .. }))
                || row.revision != *intent_revision
                || row.membership_epoch != epoch
            {
                return Err(stale());
            }
            let mut result = Value::Null;
            let mut updated = row.preview;
            let mut turn = None;
            let status = match &input.operation {
                CastCommand::BeginLongCast {
                    replace_concentration,
                    ..
                } if row.status == "prepared" => {
                    if sheet.revision != input.expected_revision
                        || row.encounter_id.zip(row.turn_number)
                            != combat.as_ref().and_then(AbilityCombat::casting_boundary)
                    {
                        return Err(stale());
                    }
                    let plan = preview::evaluate(
                        &mut tx,
                        campaign,
                        &actor,
                        &sheet,
                        combat.as_mut(),
                        &row.selection,
                    )
                    .await?;
                    if plan.view != updated {
                        return Err(stale());
                    }
                    long_cast::begin(
                        &mut tx,
                        campaign,
                        &actor,
                        &mut sheet,
                        combat.as_mut(),
                        *intent_id,
                        session,
                        meta.command_id,
                        &row.selection,
                        &plan,
                        *replace_concentration,
                        &mut updated,
                    )
                    .await?
                }
                CastCommand::FinishLongCast {
                    elapsed_attested,
                    abandon,
                    recorded_action,
                    created_material,
                    ..
                } if row.status == "casting" => {
                    if sheet.revision != input.expected_revision {
                        return Err(stale());
                    }
                    if !abandon {
                        reactions::allow_completion(&mut tx, *intent_id).await?;
                    }
                    let (status, facts) = long_cast::finish(
                        &mut tx,
                        campaign,
                        &actor,
                        &mut sheet,
                        combat.as_mut(),
                        session,
                        meta.command_id,
                        *intent_id,
                        &row.selection,
                        *elapsed_attested,
                        *abandon,
                        *recorded_action,
                        created_material.as_ref(),
                        &mut updated,
                    )
                    .await?;
                    turn = facts;
                    status
                }
                CastCommand::Cancel { .. } if row.status == "prepared" => "cancelled",
                CastCommand::Confirm {
                    created_material, ..
                } if row.status == "announced" => {
                    if created_material.is_some() {
                        return Err(Problem::conflict(
                            "Il lancio annunciato ha già registrato l’origine delle componenti.",
                        ));
                    }
                    // Automatic projectiles are already released by Announce.
                    if updated.pointer("/option/metaProfile/automaticProjectiles")
                        != Some(&Value::Bool(true))
                    {
                        checks::validate_completion(&sheet.state)?;
                    }
                    reactions::allow_completion(&mut tx, *intent_id).await?;
                    "confirmed"
                }
                CastCommand::Announce {
                    replace_concentration,
                    casting_die,
                    ..
                }
                | CastCommand::Confirm {
                    replace_concentration,
                    casting_die,
                    ..
                } if row.status == "prepared" => {
                    if sheet.revision != input.expected_revision
                        || updated["revision"] != input.expected_revision
                    {
                        return Err(stale());
                    }
                    if row.encounter_id.zip(row.turn_number)
                        != combat.as_ref().and_then(AbilityCombat::casting_boundary)
                    {
                        return Err(stale());
                    }
                    let announcing = matches!(input.operation, CastCommand::Announce { .. });
                    let selection = &row.selection.0;
                    if announcing && (session.is_none() || selection.reaction_id.is_some()) {
                        return Err(Problem::bad(
                            "Il lancio richiede una sessione e una finestra di intervento distinta.",
                        ));
                    }
                    let prepared = preview::evaluate(
                        &mut tx,
                        campaign,
                        &actor,
                        &sheet,
                        combat.as_mut(),
                        selection,
                    )
                    .await?;
                    if prepared.view != updated {
                        return Err(stale());
                    }
                    let alternative = match &input.operation {
                        CastCommand::Confirm {
                            created_material: Some(material),
                            ..
                        } => {
                            let mut choice = selection.clone();
                            choice.created_material = Some(material.clone());
                            Some(choice)
                        }
                        _ => None,
                    };
                    let choice = alternative.as_ref().unwrap_or(selection);
                    let plan = if alternative.is_some() {
                        preview::evaluate(
                            &mut tx,
                            campaign,
                            &actor,
                            &sheet,
                            combat.as_mut(),
                            choice,
                        )
                        .await?
                    } else {
                        prepared
                    };
                    if !plan.ready {
                        return Err(Problem::conflict(
                            "Completa i requisiti dell’anteprima prima del lancio.",
                        ));
                    }
                    if announcing && plan.fails_with_created_material {
                        return Err(Problem::conflict(
                            "Conferma il tentativo al tavolo per registrare il fallimento della componente creata.",
                        ));
                    }
                    let outcome = checks::resolve(&plan.view["castingCheck"], *casting_die)?;
                    let delayed = outcome == checks::Outcome::Delayed;
                    let retrospective = plan.view["longCasting"].is_object();
                    let starts_concentration =
                        plan.option.concentration || delayed || retrospective;
                    if starts_concentration
                        && plan.concentration.is_some()
                        && !*replace_concentration
                    {
                        return Err(Problem::conflict(
                            "Conferma la sostituzione della concentrazione.",
                        ));
                    }
                    let temporary = choice.resource_id.is_some_and(|id| {
                        resources::rows(&sheet.state["resources"]).any(|r| {
                            r["id"] == id.to_string() && r["extraUnspent"].as_u64().unwrap_or(0) > 0
                        })
                    });
                    let (paid, private) = payment::apply(
                        &mut tx,
                        campaign,
                        &actor,
                        &mut sheet,
                        combat.as_mut(),
                        choice,
                        &plan,
                    )
                    .await?;
                    if !plan.fails_with_created_material {
                        target_usage::record(&mut tx, *intent_id, plan.target_check.as_ref())
                            .await?;
                    }
                    sheet.revision = save(
                        &mut tx,
                        campaign,
                        character,
                        Some(&sheet.state),
                        private.as_ref(),
                    )
                    .await?;
                    let focus_started = if starts_concentration {
                        concentration::replace(
                            &mut tx,
                            &actor,
                            concentration::Cast {
                                campaign,
                                character,
                                session,
                                command: meta.command_id,
                                source: &choice.spell,
                                release: plan.release,
                                edition: plan.core_edition,
                                expected: plan.concentration,
                                save_advantage: plan.save_advantage,
                                duration: concentration::rounds(&plan.option.duration)
                                    .filter(|_| !delayed)
                                    .map(|rounds| {
                                        combat.as_ref().map_or_else(
                                            || Duration::unanchored(character, rounds),
                                            |state| state.duration(character, rounds),
                                        )
                                    }),
                            },
                        )
                        .await?
                    } else {
                        false
                    };
                    let interrupted = outcome == checks::Outcome::Failed
                        || plan.fails_with_created_material
                        || starts_concentration && !focus_started;
                    if interrupted {
                        if focus_started {
                            concentration::finish(
                                &mut tx,
                                &actor,
                                concentration::End {
                                    campaign,
                                    character,
                                    id: meta.command_id,
                                    session,
                                    command: meta.command_id,
                                    reason: "castingFailed",
                                    bump_caster: false,
                                },
                            )
                            .await?;
                        }
                        if let Some(window) = choice.reaction_id {
                            reactions::fail(&mut tx, campaign, &sheet, window).await?;
                        }
                    } else if let Some(window) = choice.reaction_id {
                        reactions::accept(
                            &mut tx,
                            campaign,
                            &actor,
                            &sheet,
                            window,
                            choice,
                            &plan,
                            combat.as_ref(),
                            meta.command_id,
                        )
                        .await?;
                    }
                    if retrospective
                        && focus_started
                        && !interrupted
                        && !delayed
                        && !plan.option.concentration
                    {
                        concentration::finish(
                            &mut tx,
                            &actor,
                            concentration::End {
                                campaign,
                                character,
                                id: meta.command_id,
                                session,
                                command: meta.command_id,
                                reason: "castingCompleted",
                                bump_caster: false,
                            },
                        )
                        .await?;
                    }
                    sqlx::query("UPDATE grimoria.magic_casts SET spell_release_id=$2 WHERE id=$1")
                        .bind(intent_id)
                        .bind(plan.release)
                        .execute(&mut *tx)
                        .await?;
                    updated = plan.view.clone();
                    updated["payments"] = paid;
                    updated["temporarySlot"] = json!(temporary);
                    updated["concentrationAfter"] = json!(
                        (focus_started && !interrupted && (plan.option.concentration || delayed))
                            .then_some(meta.command_id)
                    );
                    turn = plan.turn;

                    changed_for_character(
                        &mut tx,
                        campaign,
                        sheet.account_id,
                        "character.sheet_changed",
                    )
                    .await?;
                    if let Some(die) = casting_die {
                        updated["physicalCastingDie"] = json!(die);
                    }
                    if starts_concentration && !focus_started {
                        updated["interruptionReason"] = json!("incapacitatedOnReplacement");
                    }
                    if plan.fails_with_created_material {
                        updated["interruptionReason"] = json!("createdMaterial");
                    }
                    if delayed && !interrupted {
                        updated["delayedAt"] = json!(
                            combat
                                .as_ref()
                                .and_then(AbilityCombat::own_cast_round)
                                .map(|(id, round)| json!({"encounterId":id,"round":round}))
                        );
                        updated["openReactionAfterDelay"] = json!(announcing);
                        "delayed"
                    } else if interrupted {
                        "interrupted"
                    } else if announcing {
                        "announced"
                    } else {
                        "confirmed"
                    }
                }
                CastCommand::FinishDelayed {
                    abandon,
                    next_turn_attested,
                    recorded_action,
                    ..
                } if row.status == "delayed" => {
                    if sheet.revision != input.expected_revision {
                        return Err(stale());
                    }
                    let status = checks::finish(
                        &mut tx,
                        &actor,
                        campaign,
                        &sheet,
                        session,
                        meta.command_id,
                        &mut updated,
                        combat.as_mut(),
                        *abandon,
                        *next_turn_attested,
                        *recorded_action,
                    )
                    .await?;
                    sheet.revision = sqlx::query_scalar(
                        "SELECT revision FROM grimoria.character_sheets WHERE character_id=$1",
                    )
                    .bind(character)
                    .fetch_one(&mut *tx)
                    .await?;
                    status
                }
                CastCommand::Report {
                    save_receipt,
                    total,
                    target_index,
                    result_kind,
                    final_result,
                    dice,
                    damage_components,
                    missed,
                    ..
                } if row.status == "confirmed" => {
                    result = reports::record(
                        &updated,
                        row.selection.targets.len(),
                        row.result.as_ref(),
                        &reports::PhysicalResult {
                            total: *total,
                            target_index: *target_index,
                            result_kind: result_kind.clone(),
                            dice: dice.clone(),
                            damage_components: damage_components.clone(),
                            missed: *missed,
                        },
                    )?;
                    if let Some(receipt) = save_receipt {
                        reports::link_save(
                            &mut tx,
                            &actor,
                            reports::SaveLink {
                                campaign,
                                cast: *intent_id,
                                session,
                                command: meta.command_id,
                                target_index: *target_index,
                                receipt,
                            },
                            &mut result,
                        )
                        .await?;
                    }
                    if final_result.unwrap_or(true) {
                        "resolved"
                    } else {
                        "confirmed"
                    }
                }
                CastCommand::SettleMaterial { event_attested, .. }
                    if matches!(row.status.as_str(), "confirmed" | "resolved") =>
                {
                    if sheet.revision != input.expected_revision
                        || !*event_attested
                        || updated["deferredMaterial"]["status"] != "pending"
                    {
                        return Err(Problem::conflict(
                            "Verifica lo stato del materiale e l’evento che ne determina il consumo.",
                        ));
                    }
                    if cast_list(
                        &mut tx,
                        campaign,
                        session,
                        Some((character, epoch)),
                        &actor,
                        Some(*intent_id),
                    )
                    .await?
                    .is_empty()
                    {
                        return Err(Problem::missing());
                    }
                    if updated["deferredMaterial"]["timing"] == "effectEnd"
                        && let Some(id) = updated["concentrationAfter"]
                            .as_str()
                            .and_then(|v| Uuid::parse_str(v).ok())
                        && concentration::current(&mut tx, campaign, character).await? == Some(id)
                    {
                        return Err(Problem::conflict(
                            "La concentrazione su questo lancio è ancora attiva.",
                        ));
                    }
                    payment::settle_material(
                        &mut tx,
                        campaign,
                        &actor,
                        &mut sheet,
                        &row.selection,
                        &mut updated,
                        meta.command_id,
                    )
                    .await?;
                    if row.status == "confirmed" {
                        "confirmed"
                    } else {
                        "resolved"
                    }
                }
                CastCommand::Reroll {
                    result_index,
                    metamagic,
                    replacements,
                    final_result,
                    ..
                } if matches!(row.status.as_str(), "confirmed" | "resolved") => {
                    if sheet.revision != input.expected_revision {
                        return Err(stale());
                    }
                    health::require_unapplied(&mut tx, *intent_id, *result_index).await?;
                    result = reports::reroll(
                        &mut tx,
                        campaign,
                        &actor,
                        &mut sheet,
                        &updated,
                        row.result.as_ref(),
                        *result_index,
                        metamagic,
                        replacements,
                    )
                    .await?;
                    sheet.revision =
                        save(&mut tx, campaign, character, Some(&sheet.state), None).await?;
                    changed_for_character(
                        &mut tx,
                        campaign,
                        sheet.account_id,
                        "character.sheet_changed",
                    )
                    .await?;
                    if row.status == "resolved" || final_result.unwrap_or(false) {
                        "resolved"
                    } else {
                        "confirmed"
                    }
                }
                _ => return Err(stale()),
            };
            let newly_confirmed = status == "confirmed"
                && matches!(
                    row.status.as_str(),
                    "prepared" | "announced" | "delayed" | "casting"
                );
            let releasing_projectiles = matches!(status, "announced" | "confirmed")
                && matches!(row.status.as_str(), "prepared" | "delayed" | "casting")
                && updated.pointer("/option/metaProfile/automaticProjectiles")
                    == Some(&Value::Bool(true));
            if newly_confirmed || releasing_projectiles {
                let item = (row.selection.mode == Mode::Item)
                    .then_some(row.selection.item_id)
                    .flatten();
                crate::platform::game::effects::suppression::capture_cast(
                    &mut tx, campaign, character, *intent_id, item,
                )
                .await?;
            }
            if newly_confirmed
                && updated["option"]["concentration"] == true
                && target_usage::can_affect(&mut tx, *intent_id).await?
                && let Some(focus) = updated["concentrationAfter"]
                    .as_str()
                    .and_then(|id| Uuid::parse_str(id).ok())
                && let Some(revision) =
                    crate::platform::game::effects::suppression::activate_center(
                        &mut tx,
                        campaign,
                        character,
                        *intent_id,
                        &row.selection.spell,
                        focus,
                    )
                    .await?
            {
                sheet.revision = revision;
            }
            if newly_confirmed && updated["spellIdentification"] == true {
                identification::finish(
                    &mut tx,
                    campaign,
                    &actor,
                    &sheet,
                    &input.operation,
                    &row.selection,
                    &mut updated,
                )
                .await?;
            }
            // Capture existing wards once, when the projectiles are actually released.
            if releasing_projectiles {
                sqlx::query("UPDATE grimoria.magic_casts SET projectiles_at=now() WHERE id=$1")
                    .bind(intent_id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(include_str!("projectiles.sql"))
                    .bind(campaign)
                    .bind(intent_id)
                    .bind(session)
                    .execute(&mut *tx)
                    .await?;
            }
            let next:i32=sqlx::query_scalar("UPDATE grimoria.magic_casts SET status=$2,revision=revision+1,updated_at=clock_timestamp(),preview=$3,result=COALESCE($4,result),
                encounter_id=COALESCE($5,encounter_id),turn_number=COALESCE($6,turn_number),turn_cast=COALESCE($7,turn_cast) WHERE id=$1 RETURNING revision")
                .bind(intent_id).bind(status).bind(updated).bind((!result.is_null()).then_some(result))
                .bind(turn.map(|v|v.0)).bind(turn.map(|v|v.1)).bind(turn.map(|v|DbJson(v.2))).fetch_one(&mut *tx).await?;
            if newly_confirmed {
                crate::platform::combat::confirm_recast(
                    &mut tx,
                    &actor,
                    campaign,
                    *intent_id,
                    meta.command_id,
                )
                .await?;
            }
            if newly_confirmed && row.selection.mode == Mode::Item {
                if sentient::after_wielder_cast(
                    &mut tx,
                    &actor,
                    *intent_id,
                    campaign,
                    &sheet,
                    epoch,
                    session,
                    combat.as_ref().and_then(AbilityCombat::casting_boundary),
                    meta.command_id,
                    &row.selection,
                )
                .await?
                {
                    sheet.revision = sqlx::query_scalar(
                        "SELECT revision FROM grimoria.character_sheets WHERE character_id=$1",
                    )
                    .bind(character)
                    .fetch_one(&mut *tx)
                    .await?;
                }
            }
            (*intent_id, next, status)
        }
    };
    let receipt = json!({"commandId":meta.command_id,"intentId":id,"intentRevision":revision,"status":status,"revision":sheet.revision});
    if !matches!(input.operation, CastCommand::SettleMaterial { .. })
        && matches!(
            status,
            "confirmed" | "announced" | "interrupted" | "delayed" | "casting"
        )
    {
        reactions::notify_cast(&mut tx, campaign, session, &actor, character, id).await?;
    }
    changed_for_character(&mut tx, campaign, sheet.account_id, "magic.changed").await?;
    if matches!(
        status,
        "confirmed" | "resolved" | "announced" | "delayed" | "interrupted" | "casting"
    ) {
        record_event(
            &mut tx,
            campaign,
            &actor,
            GameEvent {
                kind,
                session_id: session,
                character_id: Some(character),
                command_id: Some(meta.command_id),
                before: Value::Null,
                after: json!({"intentId":id,"status":status}),
                disclosure: None,
            },
        )
        .await?;
    }
    complete(&mut tx, campaign, &actor, &meta, &receipt).await?;
    tx.commit().await?;
    Ok(Json(receipt))
}

async fn owner_epoch(tx: &mut Tx<'_>, campaign: Uuid, sheet: &LockedSheet) -> Result<Uuid> {
    let joined=sqlx::query_scalar("SELECT joined_at FROM grimoria.memberships WHERE campaign_id=$1 AND account_id=$2 AND revoked_at IS NULL")
        .bind(campaign).bind(sheet.account_id).fetch_one(&mut **tx).await?;
    Ok(crate::platform::game::membership_epoch(
        campaign,
        sheet.account_id,
        joined,
    ))
}
fn stale() -> Problem {
    Problem::conflict("La risoluzione è cambiata. Riapri l’anteprima corrente.")
}

async fn character_casts(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    let (sheet, _) = lock_sheets(&mut tx, campaign, character, &actor, None, false).await?;
    let epoch = owner_epoch(&mut tx, campaign, &sheet).await?;
    let session = live_session(&mut tx, campaign).await?;
    let mut records = cast_list(
        &mut tx,
        campaign,
        session,
        Some((character, epoch)),
        &actor,
        None,
    )
    .await?;
    let pins =
        sheet_references(&mut tx, campaign, actor.account_id, actor.is_dm, character).await?;
    let inventory = equipment::sheet_items(&mut tx, campaign, character).await?;
    let pools = resources::visible_pools(&sheet.state, &sheet.report, &pins);
    let additional =
        alternatives::available(&mut tx, campaign, &actor, &sheet, &pins, &inventory, &pools)
            .await?;
    if !actor.is_dm && !records.is_empty() {
        let combat = AbilityCombat::read(&mut tx, campaign, character, &actor, false).await?;
        let mut allowed: BTreeMap<_, _> = recipients(&mut tx, campaign, &actor, sheet.account_id)
            .await?
            .into_iter()
            .map(|r| (("person".to_string(), r.id.to_string()), r.name))
            .collect();
        if let Some(window) = combat.as_ref() {
            for row in window.casting_targets(&actor, character) {
                if let (Some(id), Some(name)) = (row["id"].as_str(), row["name"].as_str()) {
                    allowed.insert(("creature".to_string(), id.to_owned()), name.to_owned());
                }
            }
        }
        let identified_objects: BTreeMap<_, _> = if records
            .iter()
            .any(|cast| cast["preview"]["spellIdentification"] == true)
        {
            inventory::identification::targets(&mut tx, campaign, &actor, character)
                .await?
                .into_iter()
                .filter_map(|row| {
                    Some((
                        row["id"].as_str()?.to_owned(),
                        row["name"].as_str()?.to_owned(),
                    ))
                })
                .collect()
        } else {
            BTreeMap::new()
        };
        let visible_items: BTreeSet<_> = additional.iter().filter_map(|a| a.item_id()).collect();
        let visible_refs: BTreeSet<_> = pins.iter().map(resources::entry_reference).collect();
        let owned_items: BTreeSet<_> = inventory.owned().iter().map(|item| item.id).collect();
        for cast in &mut records {
            for (field, wrapped) in [
                ("/preview/postRollOptions", true),
                ("/preview/option/compatibleMetamagic", false),
            ] {
                if let Some(options) = cast.pointer_mut(field).and_then(Value::as_array_mut) {
                    options.retain(|option| {
                        resources::read_reference(if wrapped {
                            &option["reference"]
                        } else {
                            option
                        })
                        .is_some_and(|r| visible_refs.contains(&r))
                    });
                }
            }
            if let Some(meta) = cast
                .pointer_mut("/preview/metamagic")
                .and_then(Value::as_object_mut)
            {
                meta.remove("balances");
            }
            for field in ["focusId", "materialId"] {
                if cast["selection"][field]
                    .as_str()
                    .and_then(|id| Uuid::parse_str(id).ok())
                    .is_some_and(|id| !owned_items.contains(&id))
                {
                    cast["selection"][field] = Value::Null;
                    if field == "materialId" {
                        cast["preview"]["materialCost"] = Value::Null;
                    }
                }
            }
            if let Some(parts) = cast["selection"]["materialParts"].as_array_mut() {
                for part in parts {
                    if part["itemId"]
                        .as_str()
                        .and_then(|s| Uuid::parse_str(s).ok())
                        .is_some_and(|id| !owned_items.contains(&id))
                    {
                        part["itemId"] = Value::Null;
                    }
                }
            }
            // An archived selection can outlive a reveal, transfer or encounter.
            let identifies = cast["preview"]["spellIdentification"] == true;
            for field in ["/selection/targets", "/preview/targets"] {
                for target in cast
                    .pointer_mut(field)
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    if let (Some(kind), Some(id)) = (target["kind"].as_str(), target["id"].as_str())
                    {
                        let visible_name = if identifies && kind == "object" {
                            identified_objects.get(id)
                        } else {
                            allowed.get(&(kind.to_owned(), id.to_owned()))
                        };
                        if let Some(name) = visible_name {
                            if target.get("name").is_some() {
                                target["name"] = json!(name);
                            }
                        } else {
                            *target = json!({"kind":"description","text":"Bersaglio al tavolo","name":"Bersaglio al tavolo"});
                        }
                    }
                }
            }
            if let Some(item) = cast.pointer("/selection/itemId").and_then(Value::as_str)
                && Uuid::parse_str(item).is_ok_and(|id| !visible_items.contains(&id))
            {
                cast["selection"]["itemId"] = Value::Null;
                cast["preview"]["option"]["itemId"] = Value::Null;
                cast["preview"]["option"]["sourceName"] = json!("Oggetto");
            }
        }
    }
    let mut additional_spells = BTreeMap::new();
    for origin in additional {
        additional_spells
            .entry((origin.spell.clone(), origin.source.clone()))
            .or_insert_with(|| {
                json!({"spell":origin.spell,"releaseId":origin.release,"name":origin.spell_name,
                "level":origin.base_level,"sourceName":origin.name})
            });
    }
    let reactions = reactions::visible(&mut tx, campaign, &actor, &sheet, epoch, session).await?;
    tx.commit().await?;
    Ok(Json(
        json!({"casts":records,"reactions":reactions,"additionalSpells":additional_spells.into_values().collect::<Vec<_>>()}),
    ))
}
async fn dm_casts(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let session = live_session(&mut tx, campaign).await?;
    let records = cast_list(&mut tx, campaign, session, None, &actor, None).await?;
    tx.commit().await?;
    Ok(Json(json!({"casts":records})))
}
async fn cast_list(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Option<Uuid>,
    scope: Option<(Uuid, Uuid)>,
    actor: &GameActor,
    cast: Option<Uuid>,
) -> Result<Vec<Value>> {
    Ok(sqlx::query_scalar(include_str!("casts.sql"))
        .bind(campaign)
        .bind(session)
        .bind(scope.map(|s| s.0))
        .bind(scope.map(|s| s.1))
        .bind(actor.account_id)
        .bind(actor.is_dm)
        .bind(cast)
        .fetch_all(&mut **tx)
        .await?)
}
