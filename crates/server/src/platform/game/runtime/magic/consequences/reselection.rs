//! One paid action changes the selected bodies on an existing cast.

use super::*;
use crate::platform::{
    builder::storage::append_history,
    game::{effects::suppression, transformation::reselection as form},
};

fn caster_blocked(state: &Value, rule: form::Rules, origin: suppression::Origin) -> Result<bool> {
    Ok(effects::activation_incapacitated(state)?
        || suppression::suppresses_ongoing_spell(state, origin)?
        || matches!(rule.action, form::Action::MagicAction)
            && suppression::blocks_magic_action(state)?)
}

pub(super) async fn rule_for_read(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    cast: &Cast,
) -> Result<Option<form::Rules>> {
    let Some(rule) = cast.form_reselection() else {
        return Ok(None);
    };
    let state: Option<Value> = sqlx::query_scalar(
        "SELECT s.state FROM grimoria.character_sheets s
         JOIN grimoria.characters c ON (c.campaign_id,c.id)=(s.campaign_id,s.character_id)
         WHERE s.campaign_id=$1 AND s.character_id=$2 AND c.status='active'",
    )
    .bind(campaign)
    .bind(cast.character_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(state) = state else {
        return Ok(None);
    };
    let origin = cast.ongoing_spell_origin(tx, campaign).await?;
    Ok((!caster_blocked(&state, rule, origin)?).then_some(rule))
}

fn protected() -> Problem {
    Problem::conflict("L’antimagia sospende la trasformazione di questo destinatario.")
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Edit {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_session_id: Uuid,
    cast_revision: i32,
    expected_turn: Option<AbilityTurn>,
    #[serde(default)]
    confirmed_at_table: bool,
    forms: Vec<Choice>,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Recipient {
    Character {
        character_id: Uuid,
        expected_revision: i32,
    },
    Creature {
        encounter_id: Uuid,
        participant_id: Uuid,
        expected_revision: i32,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Choice {
    recipient: Recipient,
    effect_id: Uuid,
    expected_form: EntryRef,
    transformation: transformation::Selection,
}

impl Choice {
    fn form(&self) -> form::Choice<'_> {
        form::Choice {
            effect: self.effect_id,
            expected_form: &self.expected_form,
            selection: &self.transformation,
        }
    }
}

pub(super) async fn apply(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Edit>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let session = input.expected_session_id;
    require_session(&mut tx, campaign, Some(session)).await?;
    concentration::lock(&mut tx, campaign).await?;
    if input
        .forms
        .iter()
        .any(|choice| choice.transformation.selects_gear())
    {
        inventory::lock_campaign(&mut tx, campaign, true).await?;
    }
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(receipt) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "magic.forms_reselected",
        &(id, &input),
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(receipt));
    }
    let cast = read(&mut tx, campaign, id, session).await?;
    let mut combat =
        AbilityCombat::read(&mut tx, campaign, cast.character_id, &actor, true).await?;
    let revision: i32 =
        sqlx::query_scalar("SELECT revision FROM grimoria.magic_casts WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    let definition = cast.transformation.as_ref().ok_or_else(Problem::missing)?;
    let rule = definition.0.reselection().ok_or_else(Problem::missing)?;
    if revision != input.cast_revision
        || revision != cast.revision
        || !cast.available(&mut tx, campaign).await?
    {
        return Err(stale());
    }
    let mut characters = BTreeMap::new();
    let mut creatures = Vec::new();
    let mut selected = BTreeSet::new();
    if input.forms.is_empty() {
        return Err(Problem::bad("Seleziona almeno una forma da cambiare."));
    }
    for choice in &input.forms {
        match choice.recipient {
            Recipient::Character {
                character_id,
                expected_revision,
            } => {
                if cast.blocks_character(character_id) {
                    return Err(protected());
                }
                if matches!(rule.targets, form::Targets::Caster)
                    && character_id != cast.character_id
                    || characters
                        .insert(character_id, (expected_revision, choice))
                        .is_some()
                {
                    return Err(Problem::bad(
                        "Il destinatario deve comparire una volta e appartenere al lancio.",
                    ));
                }
            }
            Recipient::Creature {
                encounter_id,
                participant_id,
                expected_revision,
            } => {
                if cast.blocks_creature(participant_id) {
                    return Err(protected());
                }
                if matches!(rule.targets, form::Targets::Caster)
                    || !selected.insert((encounter_id, participant_id))
                {
                    return Err(Problem::bad(
                        "Il destinatario deve comparire una volta e appartenere al lancio.",
                    ));
                }
                creatures.push(combat::CreatureFormChoice {
                    encounter: encounter_id,
                    participant: participant_id,
                    expected_revision,
                    choice: choice.form(),
                });
            }
        }
    }
    let (caster, _) = lock_sheets(&mut tx, campaign, cast.character_id, &actor, None, true).await?;
    caster.playable(&mut tx).await?;
    let origin = cast.ongoing_spell_origin(&mut tx, campaign).await?;
    if caster_blocked(&caster.state, rule, origin)? {
        return Err(Problem::conflict(
            "Lo stato di chi lancia impedisce il cambio di forma.",
        ));
    }
    if combat.as_ref().map(AbilityCombat::turn) != input.expected_turn {
        return Err(Problem::conflict(
            "Il turno è cambiato. Aggiorna il lancio.",
        ));
    }
    let before_payment = combat.as_ref().map(AbilityCombat::encounter_version);
    if let Some(combat) = &mut combat {
        if rule.subsequent_turn
            && combat
                .casting_boundary()
                .is_some_and(|boundary| Some(boundary) == cast.completion_boundary())
        {
            return Err(Problem::conflict(
                "Questo cambio richiede un turno successivo al lancio.",
            ));
        }
        combat.spend_form_action(&mut tx, campaign, &actor).await?;
    } else if !input.confirmed_at_table {
        return Err(Problem::bad(
            "Conferma l’azione al tavolo prima di cambiare forma.",
        ));
    }
    let mut forms = combat::reselect_creature_forms(
        &mut tx,
        &actor,
        campaign,
        session,
        id,
        meta.command_id,
        before_payment,
        origin,
        &creatures,
    )
    .await?;
    for (character_id, (expected_revision, selected)) in characters {
        let linked: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM grimoria.magic_cast_effects
            WHERE cast_id=$1 AND character_id=$2 AND effect_id=$3)",
        )
        .bind(id)
        .bind(character_id)
        .bind(selected.effect_id)
        .fetch_one(&mut *tx)
        .await?;
        if !linked {
            return Err(Problem::missing());
        }
        let (sheet, _) = lock_sheets(&mut tx, campaign, character_id, &actor, None, true).await?;
        if sheet.revision != expected_revision {
            return Err(stale());
        }
        if suppression::suppresses_ongoing_spell(&sheet.state, origin)? {
            return Err(protected());
        }
        let ground = inventory::shape::apply(
            &mut tx,
            &actor,
            inventory::shape::Change {
                campaign,
                character: character_id,
                session,
                command: meta,
                definition: &definition.0,
                selection: &selected.transformation,
            },
        )
        .await?;
        let mut state = if ground.is_some() {
            lock_sheets(&mut tx, campaign, character_id, &actor, None, true)
                .await?
                .0
                .state
        } else {
            sheet.state
        };
        form::character(
            &mut tx,
            campaign,
            character_id,
            sheet.account_id,
            &mut state,
            &selected.form(),
        )
        .await?;
        let revision = save(&mut tx, campaign, character_id, Some(&state), None).await?;
        let mut changed =
            json!({"characterId":character_id,"effectId":selected.effect_id,"revision":revision});
        if let Some(ground) = ground {
            changed["depositId"] = json!(ground);
        }
        let kind = "character.form_reselected";
        let event = record_event(
            &mut tx,
            campaign,
            &actor,
            GameEvent {
                kind,
                session_id: Some(session),
                character_id: Some(character_id),
                command_id: Some(meta.command_id),
                before: json!({"form":selected.expected_form}),
                after: json!({"effectId":selected.effect_id}),
                disclosure: None,
            },
        )
        .await?;
        append_history(
            &mut tx,
            campaign,
            character_id,
            revision,
            actor.account_id,
            kind,
            json!({"effectId":selected.effect_id,"gameEventId":event}),
        )
        .await?;
        changed_for_character(
            &mut tx,
            campaign,
            sheet.account_id,
            "character.sheet_changed",
        )
        .await?;
        forms.push(changed);
    }
    let revision: i32 = sqlx::query_scalar(
        "UPDATE grimoria.magic_casts SET revision=revision+1 WHERE id=$1 RETURNING revision",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let receipt = json!({"intentId":id,"castRevision":revision,"forms":forms});
    complete(&mut tx, campaign, &actor, &meta, &receipt).await?;
    tx.commit().await?;
    Ok(Json(receipt))
}
