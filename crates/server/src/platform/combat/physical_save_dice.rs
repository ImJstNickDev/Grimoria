use super::{
    Result, Stored, Tx, Uuid, Value, creature_actions, creature_sphere, damage_reactions, game,
    json, load, model::uid, rules,
};
use crate::platform::{Problem, builder::storage::combat_runtime};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::post,
};
use game::effects::{self, BonusDie, CheckScope, NextPhysicalDice};
use grimoria_compendium::builder::{Ability, ModifierOperation, RuntimeStatistics};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use time::OffsetDateTime;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Mode {
    Normal,
    Advantage,
    Disadvantage,
}

#[derive(Clone, Copy)]
pub(super) enum Origin<'a> {
    Action { source: Uuid, action_id: &'a str },
    Replacement(Uuid),
    EffectWindow(Uuid),
    DamageReaction { source: Uuid, opportunity: Uuid },
    SphereRam { source: Uuid, concentration: Uuid },
    SphereEnd(Uuid),
}

impl Origin<'_> {
    fn slot(self, context: &rules::Context<'_>) -> Value {
        match self {
            Self::Action { source, action_id } => json!({
                "kind":"action","source":source,"action":action_id,"visit":context.frontier,
            }),
            Self::Replacement(id) => json!({"kind":"replacement","id":id}),
            Self::EffectWindow(id) => json!({"kind":"effectWindow","id":id}),
            Self::DamageReaction {
                source,
                opportunity,
            } => json!({
                "kind":"damageReaction","source":source,"id":opportunity,
            }),
            Self::SphereRam {
                source,
                concentration,
            } => json!({
                "kind":"sphereRam","source":source,"concentration":concentration,"visit":context.frontier,
            }),
            Self::SphereEnd(id) => json!({"kind":"sphereEnd","id":id}),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Subject<'a> {
    pub context: &'a rules::Context<'a>,
    pub participant: Uuid,
    pub ability: Ability,
    pub origin: Origin<'a>,
}

impl Subject<'_> {
    fn offer_key(self) -> Uuid {
        identity(
            "combat.physical-saving-throw.offer.v1",
            &json!({
                "encounter":self.context.encounter,"target":self.participant,"ability":self.ability,
                "slot":self.origin.slot(self.context),
            }),
        )
    }

    fn result_key(self) -> Result<Uuid> {
        let attempt = match self.origin {
            Origin::Action { .. } => {
                json!({"command":self.context.command_id.ok_or_else(Problem::internal)?,
                "actor":self.context.actor.account_id})
            }
            Origin::Replacement(id) => json!({"replacement":id}),
            Origin::EffectWindow(id) => json!({"effectWindow":id}),
            Origin::DamageReaction { opportunity, .. } => json!({"damageReaction":opportunity}),
            Origin::SphereRam { concentration, .. } => json!({"sphereRam":concentration}),
            Origin::SphereEnd(id) => json!({"sphereEnd":id}),
        };
        Ok(identity(
            "combat.physical-saving-throw.result.v1",
            &json!({
                "slot":self.offer_key(),"attempt":attempt,
            }),
        ))
    }
}

fn identity(domain: &str, data: &Value) -> Uuid {
    let mut hash = Sha256::new();
    hash.update(domain);
    hash.update(data.to_string());
    let mut value = [0; 16];
    value.copy_from_slice(&hash.finalize()[..16]);
    Uuid::from_bytes(value)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Offer {
    mode: Mode,
    automatic_failure: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    bonus_dice: Vec<BonusDie>,
    #[serde(skip_serializing_if = "Option::is_none")]
    physical_dice: Option<NextPhysicalDice>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Receipt {
    id: Uuid,
    pub(super) total: i32,
    mode: Mode,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    bonus_dice: Vec<BonusDie>,
}

pub(super) struct Attestation<'a> {
    pub total: Option<i32>,
    pub expected_token: Option<&'a str>,
    pub expected_mode: Option<Mode>,
}

struct SourceState {
    character: Option<(Uuid, Uuid)>,
    state: Value,
    statistics: RuntimeStatistics,
}

fn creature_state(member: &Value) -> Value {
    member
        .get("ruleEffects")
        .map_or_else(|| json!({}), |rows| json!({"effects":rows}))
}

async fn source_state(
    tx: &mut Tx<'_>,
    member: &Value,
    context: &rules::Context<'_>,
    write: bool,
) -> Result<SourceState> {
    if game::transformation::object::is_effective(member) {
        return Err(Problem::conflict(
            "Questa richiesta richiede un bersaglio creatura.",
        ));
    }
    let Some(character) = uid(member, "characterId") else {
        return Ok(SourceState {
            character: None,
            state: creature_state(member),
            statistics: RuntimeStatistics::default(),
        });
    };
    let runtime = combat_runtime(tx, context.campaign, context.actor, character, write).await?;
    let Some(runtime) = runtime else {
        // A character without a sheet can still report a physical result.
        return Ok(SourceState {
            character: None,
            state: json!({}),
            statistics: RuntimeStatistics::default(),
        });
    };
    let (owner, joined): (Uuid, OffsetDateTime) = sqlx::query_as(
        "SELECT c.account_id,m.joined_at FROM grimoria.characters c
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
         JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
         WHERE (c.campaign_id,c.id)=($1,$2) AND c.status='active' AND m.role='player' AND m.revoked_at IS NULL",
    ).bind(context.campaign).bind(character).fetch_optional(&mut **tx).await?
        .ok_or_else(Problem::missing)?;
    if game::transformation::object::is_effective(&runtime.state) {
        return Err(Problem::conflict(
            "Questa richiesta richiede un bersaglio creatura.",
        ));
    }
    if !runtime.playable
        || uid(member, "account") != Some(owner)
        || uid(member, "epoch") != Some(game::membership_epoch(context.campaign, owner, joined))
    {
        return Err(Problem::missing());
    }
    Ok(SourceState {
        character: Some((character, owner)),
        state: runtime.state,
        statistics: runtime.statistics,
    })
}

fn offer(source: &SourceState, subject: Subject<'_>) -> Result<Offer> {
    let key = format!("saving-throw.{}", subject.ability.key());
    let (mut advantage, mut disadvantage) = effects::roll_condition_modes(&source.state, &key)?;
    for contribution in source
        .statistics
        .values
        .get(&key)
        .into_iter()
        .flat_map(|stat| &stat.contributions)
        .filter(|effect| effect.applied)
    {
        advantage |= contribution.operation == ModifierOperation::Advantage;
        disadvantage |= contribution.operation == ModifierOperation::Disadvantage;
    }
    let automatic_failure = effects::automatic_save_failure(&source.state, &key)?;
    let (bonus_dice, physical_dice) = if automatic_failure {
        (Vec::new(), None)
    } else {
        (
            effects::bonus_dice(&source.state, CheckScope::Save)?,
            effects::next_physical_dice(
                source.state.get("effects"),
                CheckScope::Save,
                subject.offer_key(),
            )?,
        )
    };
    let mode = match (advantage, disadvantage) {
        (true, false) => Mode::Advantage,
        (false, true) => Mode::Disadvantage,
        _ => Mode::Normal,
    };
    Ok(Offer {
        mode,
        automatic_failure,
        bonus_dice,
        physical_dice,
    })
}

pub(super) async fn projection(
    tx: &mut Tx<'_>,
    member: &Value,
    subject: Subject<'_>,
) -> Result<Offer> {
    let state = source_state(tx, member, subject.context, false).await?;
    offer(&state, subject)
}

/// An automatic failure has no physical receipt and spends no dice.
pub(super) async fn confirm(
    tx: &mut Tx<'_>,
    participants: &mut [Value],
    subject: Subject<'_>,
    confirmation: Attestation<'_>,
) -> Result<Option<Receipt>> {
    let member = participants
        .iter_mut()
        .find(|member| uid(member, "id") == Some(subject.participant))
        .ok_or_else(Problem::missing)?;
    let context = subject.context;
    let mut state = source_state(tx, member, context, true).await?;
    let mut offered = offer(&state, subject)?;
    if confirmation
        .expected_mode
        .is_some_and(|mode| mode != offered.mode)
    {
        return Err(Problem::conflict(
            "La modalità del tiro è cambiata. Verifica e inserisci di nuovo il totale.",
        ));
    }
    effects::verify_physical_dice(offered.physical_dice.as_ref(), confirmation.expected_token)?;
    if offered.automatic_failure {
        return Ok(None);
    }
    let total = confirmation
        .total
        .ok_or_else(|| Problem::bad("Registra il totale del tiro fisico."))?;
    let consumed = effects::consume_next_physical_dice(
        &mut state.state,
        CheckScope::Save,
        subject.offer_key(),
        confirmation.expected_token,
    )?;
    if !consumed.is_empty() {
        if let Some((character, owner)) = state.character {
            sqlx::query(
                "UPDATE grimoria.character_sheets
                 SET state=jsonb_set(state,'{effects}',$3),revision=revision+1,updated_at=clock_timestamp()
                 WHERE campaign_id=$1 AND character_id=$2",
            ).bind(context.campaign).bind(character).bind(&state.state["effects"])
                .execute(&mut **tx).await?;
            game::changed_for_character(tx, context.campaign, owner, "character.sheet_changed")
                .await?;
        } else {
            member["ruleEffects"] = std::mem::take(&mut state.state["effects"]);
        }
        offered.bonus_dice.extend(consumed);
    }
    let receipt = Receipt {
        id: subject.result_key()?,
        total,
        mode: offered.mode,
        bonus_dice: offered.bonus_dice,
    };
    if let Some((character, _)) = state.character {
        game::record_event(
            tx,
            context.campaign,
            context.actor,
            game::GameEvent {
                kind: "character.physical_save_recorded",
                session_id: Some(context.session),
                character_id: Some(character),
                command_id: context.command_id,
                before: Value::Null,
                after: json!({"ability":subject.ability,"savingThrow":receipt}),
                disclosure: None,
            },
        )
        .await?;
    }
    Ok(Some(receipt))
}

pub(in crate::platform) fn consume_creature(
    member: &mut Value,
    scope: CheckScope,
    roll: Uuid,
    expected_token: Option<&str>,
) -> Result<Vec<BonusDie>> {
    let mut state = creature_state(member);
    let dice = effects::consume_next_physical_dice(&mut state, scope, roll, expected_token)?;
    if !dice.is_empty() {
        member["ruleEffects"] = std::mem::take(&mut state["effects"]);
    }
    Ok(dice)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Preview {
    encounter_id: Uuid,
    participant_id: Uuid,
    action_id: Option<String>,
    reaction_opportunity_id: Option<Uuid>,
    sphere_concentration_id: Option<Uuid>,
    sphere_opportunity_id: Option<Uuid>,
    target_ids: Vec<Uuid>,
    expected_revision: i32,
}

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(
        "/api/v1/campaigns/{campaign}/combat/saving-throws/preview",
        post(preview),
    )
}

async fn preview(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<Preview>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = game::begin_mechanics(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::missing());
    }
    let stored = load(&mut tx, campaign, Some(input.encounter_id), false)
        .await?
        .filter(|stored| stored.enc.active_visit())
        .ok_or_else(Problem::missing)?;
    game::require_session(&mut tx, campaign, Some(stored.session)).await?;
    super::check_revision(stored.revision, input.expected_revision)?;
    let source = stored.enc.participant(input.participant_id)?;
    if !super::suppression::present(source) || source["dead"] == true {
        return Err(Problem::missing());
    }

    if input.target_ids.len() > stored.enc.participants.len() {
        return Err(Problem::bad("Seleziona i bersagli presenti nell’incontro."));
    }
    let targets: std::collections::BTreeSet<_> = input.target_ids.into_iter().collect();
    let sphere_end = input.sphere_opportunity_id;
    let (definition, origin) = match (
        input.action_id.as_deref(),
        input.reaction_opportunity_id,
        input.sphere_concentration_id,
        sphere_end,
    ) {
        (Some(action_id), None, None, None) => (
            creature_actions::physical_save_of(source, action_id)?.ok_or_else(Problem::missing)?,
            Origin::Action {
                source: input.participant_id,
                action_id,
            },
        ),
        (None, Some(opportunity), None, None) => (
            damage_reactions::saving_throw(&stored.enc, source, opportunity, &targets)?,
            Origin::DamageReaction {
                source: input.participant_id,
                opportunity,
            },
        ),
        (None, None, Some(concentration), None) if targets.len() == 1 => (
            creature_sphere::preview_ram(&stored.enc, source, concentration)?,
            Origin::SphereRam {
                source: input.participant_id,
                concentration,
            },
        ),
        (None, None, None, Some(opportunity))
            if targets.len() == 1 && targets.contains(&input.participant_id) =>
        {
            (
                creature_sphere::preview_end(&stored.enc, opportunity, input.participant_id)?,
                Origin::SphereEnd(opportunity),
            )
        }
        _ => return Err(Problem::bad("Seleziona una sola fonte del tiro salvezza.")),
    };
    let scope = super::Scope {
        campaign,
        actor: &actor,
        cmd: None,
    };
    let context = stored.context(&scope);
    let mut offers = Vec::new();
    for target in targets {
        let member = stored.enc.participant(target)?;
        if !super::suppression::present(member)
            || member["dead"] == true
            || (sphere_end.is_none()
                && target == input.participant_id
                && !definition.can_target_source)
        {
            return Err(Problem::missing());
        }
        let facts = projection(
            &mut tx,
            member,
            Subject {
                context: &context,
                participant: target,
                ability: definition.ability,
                origin,
            },
        )
        .await?;
        offers.push(json!({"participantId":target,"offer":facts}));
    }
    tx.commit().await?;
    Ok(Json(json!({"targets":offers})))
}
