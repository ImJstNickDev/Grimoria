use super::{
    Problem, Result, builder, events, game,
    narrative_notices::{self as notices, NoticePolicy, Tx, begin},
    options,
};
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    routing::{get, put},
};
use game::effects::combat::{
    EffectSave, EffectSaveResult, prepare_effect_save, resolve_effect_save, stale_effect_save,
};
use game::effects::{BonusDie, CheckScope, bonus_dice};
use game::transformation::object;
use grimoria_compendium::builder::{
    DerivedValue, EntryRef, ModifierOperation, ProficiencyRank, RuntimeStatistics,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, types::Json as DbJson};
use time::OffsetDateTime;
use uuid::Uuid;

mod d20;
mod physical_attack;
mod physical_save_dice;
mod tool_modifiers;
mod vehicle_control;

use game::d20_substitution;

use super::combat::help::{self, CheckRoll, HelpEncounter, HelpRoll};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/narrative/rolls",
            get(list).post(create),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/rolls/tool-options",
            get(tool_modifiers::options),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/rolls/vehicle-options",
            get(vehicle_control::options),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/rolls/missile-attraction",
            get(missile_attraction),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/rolls/table-turn",
            axum::routing::post(d20::advance),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/rolls/{id}",
            get(detail),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/rolls/{id}/receipt",
            put(read_receipt),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/rolls/{id}/{character}",
            put(change),
        )
        .route(
            "/api/v1/campaigns/{campaign}/narrative/rolls/{id}/{character}/d20-substitutions",
            get(d20::options),
        )
}

async fn missile_attraction(
    State(db): State<PgPool>,
    headers: HeaderMap,
    Path(campaign): Path<Uuid>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let mut candidates = Vec::new();
    for bearer in game::effects::item_curse::bearers(&mut tx, campaign, None).await? {
        for (effect_id, _) in bearer.active_attractions {
            candidates.push(
                json!({"characterId":bearer.character_id,"name":bearer.name,"effectId":effect_id}),
            );
        }
    }
    tx.commit().await?;
    Ok(Json(json!({"candidates":candidates})))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NewRoll {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    recipients: Vec<Uuid>,
    kind: String,
    stat: Option<String>,
    label: String,
    #[serde(default)]
    instructions: String,
    mode: String,
    dc: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attack_context: Option<physical_attack::Context>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    help_context: Option<CheckRoll>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vehicle_control: Option<vehicle_control::Context>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end_effect_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effect_save_window_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expected_session_id: Option<Uuid>,
    #[serde(default)]
    public_dc: bool,
    #[serde(default)]
    adjustment: i32,
    #[serde(default, with = "time::serde::rfc3339::option")]
    deadline: Option<OffsetDateTime>,
    #[serde(default)]
    notice: NoticePolicy,
}

pub(super) fn stat_key(kind: &str, stat: Option<&str>) -> Result<Option<String>> {
    let stat = stat.unwrap_or("");
    let key = match kind {
        "ability" => format!(
            "ability.{}.modifier",
            stat.strip_prefix("ability.")
                .unwrap_or(stat)
                .trim_end_matches(".modifier")
        ),
        "save" => format!(
            "saving-throw.{}",
            stat.strip_prefix("saving-throw.").unwrap_or(stat)
        ),
        "skill" => format!("skill.{}", stat.strip_prefix("skill.").unwrap_or(stat)),
        "initiative" if stat.is_empty() || stat == "initiative" => {
            return Ok(Some("initiative".into()));
        }
        "custom" if stat.is_empty() => return Ok(None),
        _ => {
            return Err(Problem::bad(
                "Scegli il tipo di tiro e la statistica pertinente.",
            ));
        }
    };
    let valid = if kind == "ability" {
        matches!(
            key.as_str(),
            "ability.str.modifier"
                | "ability.dex.modifier"
                | "ability.con.modifier"
                | "ability.int.modifier"
                | "ability.wis.modifier"
                | "ability.cha.modifier"
        )
    } else {
        ProficiencyRank::None.valid_for(&key)
    };
    valid
        .then_some(Some(key))
        .ok_or_else(|| Problem::bad("Statistica sconosciuta."))
}

struct RollStatistics {
    revision: Option<i32>,
    modifier: Option<f64>,
    mode: Option<&'static str>,
    advantage: bool,
    disadvantage: bool,
    bonus_dice: Vec<BonusDie>,
    automatic_failure: bool,
}

impl RollStatistics {
    fn freeform(modifier: Option<f64>) -> Self {
        Self {
            revision: None,
            modifier,
            mode: None,
            advantage: false,
            disadvantage: false,
            bonus_dice: Vec::new(),
            automatic_failure: false,
        }
    }
}

fn effective_mode(requested: &str, advantage: bool, disadvantage: bool) -> Option<&'static str> {
    let mode = match (
        advantage || requested == "advantage",
        disadvantage || requested == "disadvantage",
    ) {
        (true, false) => "advantage",
        (false, true) => "disadvantage",
        _ => "normal",
    };
    (mode != requested).then_some(mode)
}

async fn modifier(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    owner: Uuid,
    character: Uuid,
    key: Option<&str>,
    adjustment: i32,
    requested_mode: &str,
    attack: Option<&physical_attack::Prepared>,
    tool: Option<&EntryRef>,
    vehicle: Option<&EntryRef>,
) -> Result<RollStatistics> {
    let Some(key) = key else {
        return Ok(RollStatistics::freeform(Some(f64::from(adjustment))));
    };
    require_creature_roller(tx, campaign, character).await?;
    if let Some(tool) = tool
        && !builder::visible_tool(tx, campaign, owner, character, tool).await?
    {
        return Err(Problem::missing());
    }
    if attack.is_none() {
        crate::platform::catalog::provenance::ensure_safe(tx, campaign).await?;
    }
    // A missing sheet or an unavailable builder leaves the roll usable as a physical declaration.
    let builder_enabled = match options::require_module_tx(tx, campaign, "character-builder").await
    {
        Ok(()) => true,
        Err(e) if e.status.as_u16() == 404 => false,
        Err(e) => return Err(e),
    };
    if !builder_enabled && attack.is_none() {
        return Ok(RollStatistics::freeform(None));
    }
    let row: Option<(i32, String, Value, Value, Option<Value>)> = sqlx::query_as(
        "SELECT revision,mode,build,state,evaluation FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2 FOR SHARE",
    )
        .bind(campaign)
        .bind(character)
        .fetch_optional(&mut **tx)
        .await?;
    let Some((revision, mode, build, state, evaluation)) = row else {
        let Some(attack) = attack else {
            return Ok(RollStatistics::freeform(None));
        };
        let (advantage, disadvantage) = attack.modes(None)?;
        let mut result = RollStatistics::freeform(Some(f64::from(adjustment)));
        result.mode = effective_mode(requested_mode, advantage, disadvantage);
        result.advantage = advantage;
        result.disadvantage = disadvantage;
        return Ok(result);
    };
    let (mut stats, refs) = if builder_enabled {
        let refs =
            builder::storage::sheet_references(tx, campaign, owner, attack.is_some(), character)
                .await?;
        let stats =
            builder::runtime_statistics::project(&mode, &build, &state, evaluation.as_ref(), &refs);
        (stats, refs)
    } else {
        (RuntimeStatistics::default(), Vec::new())
    };
    if attack.is_some() {
        stats
            .values
            .entry("roll.attack".to_owned())
            .or_insert_with(|| DerivedValue {
                base: 0.0,
                value: 0.0,
                unit: None,
                contributions: Vec::new(),
                override_value: None,
            });
    }
    game::effects::apply_statistics(&mut stats, &state, &refs)?;
    let stat = stats.values.get(key);
    let (mut advantage, mut disadvantage) = game::effects::roll_condition_modes(&state, key)?;
    if let Some(attack) = attack {
        let (context_advantage, context_disadvantage) = attack.modes(Some(&state))?;
        advantage |= context_advantage;
        disadvantage |= context_disadvantage;
    }
    for contribution in stat
        .into_iter()
        .flat_map(|stat| &stat.contributions)
        .filter(|row| row.applied)
    {
        advantage |= contribution.operation == ModifierOperation::Advantage;
        disadvantage |= contribution.operation == ModifierOperation::Disadvantage;
    }
    let check_bonus = if key.starts_with("ability.") {
        let (bonus, affected) = game::effects::ability_check_effects(&state, key)?;
        disadvantage |= affected;
        bonus
    } else {
        0.0
    };
    let report = evaluation.as_ref().unwrap_or(&Value::Null);
    let mut applied_rank = ProficiencyRank::None;
    let check_rank = stats
        .proficiency_ranks
        .get(key)
        .copied()
        .unwrap_or(ProficiencyRank::None);
    if let Some(tool) = tool {
        let tool_rank = game::tool_training_rank(&state, report, &refs, tool);
        if tool_rank >= ProficiencyRank::Proficient
            && stats.values.contains_key("proficiency.bonus")
        {
            applied_rank = tool_rank;
            if key.starts_with("skill.") && check_rank >= ProficiencyRank::Proficient {
                advantage |= tool_modifiers::revised_rule(tx, campaign, owner, report).await?;
            }
        }
    }
    if let Some(vehicle) = vehicle {
        applied_rank = applied_rank.max(vehicle_control::rank(&state, report, &refs, vehicle));
    }
    let check_proficiency_bonus = stats.values.get("proficiency.bonus").map_or(0.0, |bonus| {
        tool_modifiers::extra_bonus(check_rank, applied_rank, bonus.value)
    });
    let value = if let Some(attack) = attack {
        Some(
            stat.map_or(0.0, |v| v.value)
                + f64::from(adjustment)
                + f64::from(attack.weapon_attack_bonus()),
        )
    } else {
        stat.filter(|_| !stats.unverified_checks.contains(key))
            .map(|v| v.value + f64::from(adjustment) + check_bonus + check_proficiency_bonus)
    };
    Ok(RollStatistics {
        revision: Some(revision),
        modifier: value,
        mode: effective_mode(requested_mode, advantage, disadvantage),
        advantage,
        disadvantage,
        bonus_dice: CheckScope::for_stat(key)
            .map(|scope| bonus_dice(&state, scope))
            .transpose()?
            .unwrap_or_default(),
        automatic_failure: game::effects::automatic_save_failure(&state, key)?,
    })
}

async fn create(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<NewRoll>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    let result = create_tx(&mut tx, campaign, &actor, input).await?;
    tx.commit().await?;
    Ok(Json(result))
}

pub(super) async fn create_tx(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    input: NewRoll,
) -> Result<Value> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    game::require_enrollment(actor, input.expected_membership_epoch)?;
    input.notice.validate()?;
    if input.label.trim().is_empty()
        || input.label.chars().count() > 160
        || input.instructions.chars().count() > 4000
        || !matches!(input.mode.as_str(), "normal" | "advantage" | "disadvantage")
        || input.recipients.is_empty()
        || input.recipients.len() > 100
    {
        return Err(Problem::bad(
            "Verifica titolo, istruzioni, modalità e destinatari del tiro.",
        ));
    }
    if let Some(context) = &input.help_context {
        context.validate(&input.kind)?;
    }
    let tool = input
        .help_context
        .as_ref()
        .and_then(CheckRoll::tool_reference);
    if tool.is_some() {
        options::require_module_tx(tx, campaign, "compendium").await?;
    }
    let key = if input.kind == "attack"
        && input
            .stat
            .as_deref()
            .is_none_or(|stat| stat == "roll.attack")
    {
        Some("roll.attack".into())
    } else {
        stat_key(&input.kind, input.stat.as_deref())?
    };
    if (input.kind == "attack") != input.attack_context.is_some()
        || input.attack_context.is_some()
            && (input.recipients.len() != 1
                || input.dc.is_some()
                || input.public_dc
                || input.end_effect_id.is_some())
    {
        return Err(Problem::bad(
            "Per il tiro di attacco scegli un personaggio, il bersaglio e le circostanze. Il colpo si conferma al tavolo.",
        ));
    }
    let meta = game::CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(done) =
        game::reserve(tx, campaign, actor, &meta, "narrative.roll.create", &input).await?
    {
        return Ok(done);
    }
    if input
        .deadline
        .is_some_and(|until| until <= OffsetDateTime::now_utc())
    {
        return Err(Problem::bad("La scadenza deve essere futura."));
    }
    notices::allow_communication(tx, campaign).await?;
    let mut ids = input.recipients.clone();
    ids.sort_unstable();
    ids.dedup();
    if ids.len() != input.recipients.len() {
        return Err(Problem::bad("Destinatario duplicato."));
    }
    let session = game::live_session(tx, campaign).await?;
    if input.help_context.is_some()
        && (session.is_none()
            || input
                .expected_session_id
                .is_some_and(|expected| Some(expected) != session))
    {
        return Err(help::stale());
    }
    let vehicle = match &input.vehicle_control {
        Some(context) => Some(
            context
                .proficiency(
                    tx,
                    campaign,
                    actor,
                    &input.kind,
                    session,
                    input.expected_session_id,
                )
                .await?,
        ),
        None => None,
    };
    let attack = if let Some(context) = &input.attack_context {
        let active = session.ok_or_else(physical_attack::stale)?;
        if input
            .expected_session_id
            .is_some_and(|expected| expected != active)
        {
            return Err(physical_attack::stale());
        }
        Some(
            context
                .prepare(tx, campaign, active, ids[0], actor, meta.command_id)
                .await?,
        )
    } else {
        None
    };
    let linked = if let Some(effect) = input.end_effect_id {
        if input.kind != "save" || ids.len() != 1 || input.dc.is_none() || session.is_none() {
            return Err(Problem::bad(
                "Per terminare un effetto usa un tiro salvezza con CD e un destinatario nella sessione attiva.",
            ));
        }
        if session != input.expected_session_id {
            return Err(stale_effect_save());
        }
        let link =
            prepare_effect_save(tx, campaign, ids[0], effect, input.effect_save_window_id).await?;
        if key.as_deref() != Some(&format!("saving-throw.{}", link.ability.key())) {
            return Err(Problem::bad(
                "Il tiro salvezza non corrisponde alla fonte dell’effetto.",
            ));
        }
        Some(DbJson(link))
    } else if (input.expected_session_id.is_some()
        && attack.is_none()
        && input.help_context.is_none()
        && input.vehicle_control.is_none())
        || input.effect_save_window_id.is_some()
    {
        return Err(Problem::bad(
            "La sessione attesa si usa per un tiro collegato a un effetto.",
        ));
    } else {
        None
    };
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.narrative_rolls(id,campaign_id,session_id,author_id,kind,stat,label,instructions,mode,dc,public_dc,adjustment,deadline,attack_context,attack_critical_on_hit,help_context)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)",
    )
        .bind(id)
        .bind(campaign)
        .bind(session)
        .bind(actor.account_id)
        .bind(&input.kind)
        .bind(&key)
        .bind(input.label.trim())
        .bind(input.instructions.trim())
        .bind(&input.mode)
        .bind(input.dc)
        .bind(input.public_dc)
        .bind(input.adjustment)
        .bind(input.deadline)
        .bind(input.attack_context.as_ref().zip(attack.as_ref()).map(|(context, prepared)| DbJson(context.snapshot(prepared))))
        .bind(attack.as_ref().is_some_and(physical_attack::Prepared::critical_on_hit))
        .bind(input.help_context.as_ref().map(DbJson))
        .execute(&mut **tx)
        .await?;
    let mut recipients = Vec::new();
    for character in ids {
        let (owner,name,joined):(Uuid,String,OffsetDateTime)=sqlx::query_as(
        "SELECT c.account_id,c.name,m.joined_at
        FROM grimoria.characters c
        JOIN grimoria.memberships m ON m.account_id=c.account_id AND m.campaign_id=c.campaign_id
        JOIN grimoria.accounts a ON a.id=m.account_id
        WHERE c.id=$1 AND c.campaign_id=$2 AND c.status='active' AND m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended
        FOR SHARE OF c,m,a",
    )
            .bind(character)
            .bind(campaign)
            .fetch_one(&mut **tx)
            .await?;
        let stats = modifier(
            tx,
            campaign,
            owner,
            character,
            key.as_deref(),
            input.adjustment,
            &input.mode,
            attack.as_ref(),
            tool,
            vehicle.as_ref(),
        )
        .await?;
        sqlx::query(
        "INSERT INTO grimoria.narrative_roll_targets(campaign_id,roll_id,character_id,account_id,joined_at,name,sheet_revision,modifier,effective_mode,bonus_dice,automatic_failure,effect_save,base_roll_modes)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
    )
            .bind(campaign)
            .bind(id)
            .bind(character)
            .bind(owner)
            .bind(joined)
            .bind(name)
            .bind(stats.revision)
            .bind(stats.modifier)
            .bind(stats.mode)
            .bind(DbJson(stats.bonus_dice))
            .bind(stats.automatic_failure)
            .bind(&linked)
            .bind(DbJson(json!({"advantage":stats.advantage,"disadvantage":stats.disadvantage})))
            .execute(&mut **tx)
            .await?;
        notices::enqueue(
            tx,
            campaign,
            session,
            actor.account_id,
            owner,
            Some(character),
            "roll",
            id,
            &input.notice,
        )
        .await?;
        recipients.push(owner);
    }
    if let Some(deadline) = input.deadline {
        sqlx::query(
        "UPDATE grimoria.notifications SET deadline=$3 WHERE campaign_id=$1 AND target_kind='roll' AND target_id=$2",
    )
        .bind(campaign)
        .bind(id)
        .bind(deadline)
        .execute(&mut **tx)
        .await?;
    }
    let mut event = json!({"rollId":id,"characters":input.recipients});
    if let Some((context, proficiency)) = input.vehicle_control.as_ref().zip(vehicle) {
        event["_dmDetails"] = json!({"vehicleControl":context,"proficiency":proficiency});
    }
    game::record_event(
        tx,
        campaign,
        actor,
        game::GameEvent {
            kind: "narrative.roll.requested",
            session_id: session,
            character_id: None,
            command_id: Some(meta.command_id),
            before: Value::Null,
            after: event,
            disclosure: None,
        },
    )
    .await?;
    let outcome = json!({"id":id});
    game::complete(tx, campaign, actor, &meta, &outcome).await?;
    super::narrative::changed(tx, campaign, &recipients, "narrative.rolls").await?;
    Ok(outcome)
}

pub(in crate::platform) async fn request_item_save(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    character: Uuid,
    ability: &str,
    dc: i32,
) -> Result<Uuid> {
    request_fixed_save(
        tx,
        campaign,
        actor,
        FixedSave {
            character,
            ability,
            dc,
            mode: "normal",
        },
    )
    .await
}

pub(in crate::platform) struct FixedSave<'a> {
    pub character: Uuid,
    pub ability: &'a str,
    pub dc: i32,
    pub mode: &'static str,
}

pub(in crate::platform) async fn request_fixed_save(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    save: FixedSave<'_>,
) -> Result<Uuid> {
    let response = create_tx(
        tx,
        campaign,
        actor,
        NewRoll {
            protocol_version: 1,
            command_id: Uuid::new_v4(),
            expected_membership_epoch: actor.membership_epoch,
            recipients: vec![save.character],
            kind: "save".to_owned(),
            stat: Some(save.ability.to_owned()),
            label: "Tiro salvezza".to_owned(),
            instructions: String::new(),
            mode: save.mode.to_owned(),
            dc: Some(save.dc),
            help_context: None,
            vehicle_control: None,
            attack_context: None,
            end_effect_id: None,
            effect_save_window_id: None,
            expected_session_id: None,
            public_dc: false,
            adjustment: 0,
            deadline: None,
            notice: NoticePolicy::default(),
        },
    )
    .await?;
    serde_json::from_value(response["id"].clone()).map_err(|_| Problem::internal())
}

pub(in crate::platform) async fn request_grapple_check(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    character: Uuid,
    stat: &str,
) -> Result<Uuid> {
    let response = create_tx(
        tx,
        campaign,
        actor,
        NewRoll {
            protocol_version: 1,
            command_id: Uuid::new_v4(),
            expected_membership_epoch: actor.membership_epoch,
            recipients: vec![character],
            kind: "skill".to_owned(),
            stat: Some(stat.to_owned()),
            label: "Fuga dalla presa".to_owned(),
            instructions: "Tira fisicamente e registra il totale della prova.".to_owned(),
            mode: "normal".to_owned(),
            dc: None,
            help_context: None,
            vehicle_control: None,
            attack_context: None,
            end_effect_id: None,
            effect_save_window_id: None,
            expected_session_id: None,
            public_dc: false,
            adjustment: 0,
            deadline: None,
            notice: NoticePolicy::default(),
        },
    )
    .await?;
    serde_json::from_value(response["id"].clone()).map_err(|_| Problem::internal())
}

pub(in crate::platform) async fn request_spell_recognition(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    character: Uuid,
    stat: &str,
    dc: i32,
    class_advantage: bool,
) -> Result<Uuid> {
    let response = create_tx(
        tx,
        campaign,
        actor,
        NewRoll {
            protocol_version: 1,
            command_id: Uuid::new_v4(),
            expected_membership_epoch: actor.membership_epoch,
            recipients: vec![character],
            kind: "skill".to_owned(),
            stat: Some(stat.to_owned()),
            label: "Identificazione di un incantesimo".to_owned(),
            instructions: "Tira fisicamente e registra il totale della prova.".to_owned(),
            mode: if class_advantage {
                "advantage"
            } else {
                "normal"
            }
            .to_owned(),
            dc: Some(dc),
            help_context: None,
            vehicle_control: None,
            attack_context: None,
            end_effect_id: None,
            effect_save_window_id: None,
            expected_session_id: None,
            public_dc: false,
            adjustment: 0,
            deadline: None,
            notice: NoticePolicy::default(),
        },
    )
    .await?;
    serde_json::from_value(response["id"].clone()).map_err(|_| Problem::internal())
}

pub(in crate::platform) async fn answered_item_save_total(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    roll: Uuid,
) -> Result<Option<i32>> {
    Ok(sqlx::query_scalar(
        "SELECT total FROM grimoria.narrative_roll_targets
         WHERE campaign_id=$1 AND character_id=$2 AND roll_id=$3 AND status='answered'",
    )
    .bind(campaign)
    .bind(character)
    .bind(roll)
    .fetch_optional(&mut **tx)
    .await?
    .flatten())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct CombatPhysicalSave {
    id: Uuid,
    pub total: i32,
    mode: String,
    bonus_dice: Vec<BonusDie>,
}

pub(in crate::platform) enum CombatSaveDecision {
    AutomaticFailure { roll_id: Uuid },
    Rolled(CombatPhysicalSave),
}

pub(in crate::platform) async fn answered_combat_save(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    session: Uuid,
    character: Uuid,
    roll: Uuid,
) -> Result<Option<CombatSaveDecision>> {
    let saved: Option<(Option<i32>, bool, String, DbJson<Vec<BonusDie>>)> = sqlx::query_as(
        "SELECT t.total,t.automatic_failure,COALESCE(t.effective_mode,r.mode),t.bonus_dice
         FROM grimoria.narrative_roll_targets t JOIN grimoria.narrative_rolls r ON r.id=t.roll_id
         JOIN grimoria.characters c ON (c.campaign_id,c.id,c.account_id)=(t.campaign_id,t.character_id,t.account_id)
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id,m.joined_at)=(t.campaign_id,t.account_id,t.joined_at)
         JOIN grimoria.accounts a ON a.id=t.account_id
         WHERE (t.campaign_id,r.session_id,t.character_id,t.roll_id)=($1,$2,$3,$4)
           AND m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended AND c.status='active'
           AND r.kind='save' AND t.status='answered'",
    )
    .bind(campaign)
    .bind(session)
    .bind(character)
    .bind(roll)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(saved.and_then(
        |(total, automatic, mode, DbJson(bonus_dice))| match (total, automatic) {
            (None, true) => Some(CombatSaveDecision::AutomaticFailure { roll_id: roll }),
            (Some(total), false) => Some(CombatSaveDecision::Rolled(CombatPhysicalSave {
                id: roll,
                total,
                mode,
                bonus_dice,
            })),
            _ => None,
        },
    ))
}

pub(super) struct ConcentrationRoll {
    pub campaign: Uuid,
    pub character: Uuid,
    pub session: Option<Uuid>,
    pub dc: i32,
    pub modifier: Option<f64>,
    pub mode: &'static str,
    pub bonus_dice: Vec<BonusDie>,
}

pub(super) async fn request_concentration(
    tx: &mut Tx<'_>,
    actor: &game::GameActor,
    roll: ConcentrationRoll,
) -> Result<Option<Uuid>> {
    let owner: Option<(Uuid, String, OffsetDateTime, i32, bool)> = sqlx::query_as(
        "SELECT c.account_id,c.name,m.joined_at,s.revision,m.role='player'
         FROM grimoria.characters c
         JOIN grimoria.character_sheets s ON (s.campaign_id,s.character_id)=(c.campaign_id,c.id)
         JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
         JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
         WHERE c.campaign_id=$1 AND c.id=$2 AND c.status='active' AND m.revoked_at IS NULL",
    )
    .bind(roll.campaign)
    .bind(roll.character)
    .fetch_optional(&mut **tx)
    .await?;
    let Some((owner, name, joined_at, revision, player)) = owner else {
        return Ok(None);
    };
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.narrative_rolls
         (id,campaign_id,session_id,author_id,kind,stat,label,instructions,mode,dc,public_dc,adjustment)
         VALUES($1,$2,$3,$4,'save','saving-throw.con','Concentrazione',
                'Tira fisicamente e inserisci il totale del tiro salvezza.', $5, $6, false, 0)",
    )
    .bind(id)
    .bind(roll.campaign)
    .bind(roll.session)
    .bind(actor.account_id)
    .bind(roll.mode)
    .bind(roll.dc)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "INSERT INTO grimoria.narrative_roll_targets
         (campaign_id,roll_id,character_id,account_id,joined_at,name,sheet_revision,modifier,bonus_dice)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(roll.campaign)
    .bind(id)
    .bind(roll.character)
    .bind(owner)
    .bind(joined_at)
    .bind(name)
    .bind(revision)
    .bind(roll.modifier)
    .bind(DbJson(roll.bonus_dice))
    .execute(&mut **tx)
    .await?;
    if player {
        notices::enqueue(
            tx,
            roll.campaign,
            roll.session,
            actor.account_id,
            owner,
            Some(roll.character),
            "roll",
            id,
            &NoticePolicy::default(),
        )
        .await?;
    }
    super::narrative::changed(tx, roll.campaign, &[owner], "narrative.rolls").await?;
    Ok(Some(id))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Page {
    before: Option<Uuid>,
    limit: Option<i64>,
    pending: Option<bool>,
    answered: Option<bool>,
}
async fn projected(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    id: Option<Uuid>,
    query: &Page,
) -> Result<Value> {
    let limit = query.limit.unwrap_or(35).clamp(1, 80);
    let mut items:Vec<Value>=sqlx::query_scalar(
        r#"WITH visible AS NOT MATERIALIZED (
        SELECT t.*,n.delivered_at,n.opened_at,q.outcome concentration_outcome,q.trigger concentration_trigger,
          q.roll_id IS NOT NULL concentration,
          q.roll_id IS NOT NULL AND source.ended_at IS NULL AND r.session_id IS NOT DISTINCT FROM
            (SELECT id FROM grimoria.game_sessions WHERE campaign_id=$1 AND ended_at IS NULL) concentration_active,
          r.attack_context IS NOT NULL AND r.session_id IS NOT DISTINCT FROM
            (SELECT id FROM grimoria.game_sessions WHERE campaign_id=$1 AND ended_at IS NULL) attack_active,
          CASE WHEN t.automatic_failure THEN NOT EXISTS (
            SELECT FROM grimoria.narrative_run_effects e
            WHERE e.kind='roll' AND (e.output_id,e.character_id)=(t.roll_id,t.character_id)
          ) ELSE false END can_confirm_automatic_failure,
          CASE
            WHEN t.status='pending' AND (r.deadline<=now()
              OR (t.effect_save IS NOT NULL AND NOT grimoria.effect_save_active(t.campaign_id,t.character_id,r.session_id,t.effect_save))
              OR ((q.roll_id IS NOT NULL OR r.attack_context IS NOT NULL) AND
                r.session_id IS DISTINCT FROM (SELECT id FROM grimoria.game_sessions
                    WHERE campaign_id=$1 AND ended_at IS NULL))) THEN 'expired'
            ELSE t.status
          END effective_status
        FROM grimoria.narrative_roll_targets t JOIN grimoria.narrative_rolls r ON r.id=t.roll_id
        LEFT JOIN grimoria.concentration_checks q USING (roll_id,character_id)
        LEFT JOIN grimoria.character_concentrations source
          ON (source.campaign_id,source.character_id,source.id)=(q.campaign_id,q.character_id,q.concentration_id)
        LEFT JOIN grimoria.notifications n ON n.campaign_id=t.campaign_id
          AND n.recipient_id=t.account_id
          AND n.target_kind='roll'
          AND n.target_id=t.roll_id
          AND n.character_id=t.character_id
        WHERE t.campaign_id=$1 AND ($3 OR (t.account_id=$2 AND t.joined_at=$4 AND EXISTS(
          SELECT 1 FROM grimoria.characters c WHERE c.id=t.character_id AND c.account_id=$2 AND c.status='active')
            AND NOT EXISTS (SELECT FROM grimoria.narrative_run_effects e WHERE e.kind='roll' AND e.output_id=t.roll_id AND e.character_id=t.character_id
                AND NOT EXISTS (SELECT FROM grimoria.narrative_run_audience p WHERE (p.run_id,p.character_id)=(e.run_id,e.character_id)))))
    ), creature_visible AS NOT MATERIALIZED (
        SELECT q.*,n.delivered_at,n.opened_at,
          (SELECT member->'ruleEffects' FROM jsonb_array_elements(e.state->'participants') member
           WHERE member->>'id'=q.participant_id::text) AS physical_effects,
          (SELECT ev.after_state->'physicalDice' FROM grimoria.game_events ev
           WHERE ev.campaign_id=q.campaign_id AND ev.kind='combat.creature_concentration_check'
             AND ev.after_state->>'encounterId'=q.encounter_id::text
             AND ev.after_state->>'rollId'=q.roll_id::text
             AND ev.after_state->>'participantId'=q.participant_id::text
             AND ev.after_state ? 'physicalDice'
           ORDER BY ev.occurred_at DESC,ev.id DESC LIMIT 1) AS recorded_physical_dice,
          q.retired_at IS NULL AND e.ended_at IS NULL AND r.session_id = (
            SELECT id FROM grimoria.game_sessions WHERE campaign_id=$1 AND ended_at IS NULL) concentration_active
        FROM grimoria.creature_concentration_checks q
        JOIN grimoria.narrative_rolls r ON (r.campaign_id,r.id)=(q.campaign_id,q.roll_id)
        JOIN grimoria.combat_encounters e ON (e.campaign_id,e.id)=(q.campaign_id,q.encounter_id)
        LEFT JOIN grimoria.notifications n ON n.campaign_id=q.campaign_id AND n.recipient_id=q.account_id
          AND n.recipient_joined_at=q.joined_at AND n.target_kind='roll' AND n.target_id=q.roll_id
          AND n.character_id=q.controller_id
        WHERE q.campaign_id=$1 AND ($3 OR (q.account_id=$2 AND q.joined_at=$4
          AND EXISTS(SELECT FROM grimoria.characters c
            WHERE (c.campaign_id,c.id,c.account_id)=(q.campaign_id,q.controller_id,$2) AND c.status='active')
          AND EXISTS (
              SELECT FROM jsonb_array_elements(e.state->'participants') p
              WHERE p->>'id'=q.participant_id::text AND p->>'controller'=q.controller_id::text
                AND NOT EXISTS (SELECT FROM jsonb_array_elements_text(p->'magicSuppressedSummon') suppressor(id)
                  JOIN grimoria.character_concentrations f ON f.campaign_id=q.campaign_id
                    AND f.id::text=suppressor.id AND f.ended_at IS NULL))
          AND NOT EXISTS (SELECT FROM grimoria.combat_summons summon
              WHERE (summon.encounter_id,summon.id)=(q.encounter_id,q.participant_id)
                AND (summon.ended_at IS NOT NULL OR summon.control_lost))
          AND e.state->'participants' @> jsonb_build_array(jsonb_build_object('characterId',q.controller_id,'account',$2::uuid,'epoch',$10::uuid))))
    ) SELECT jsonb_build_object('id',r.id,'kind',r.kind,'stat',r.stat,'label',r.label,'instructions',r.instructions,'mode',
        CASE WHEN r.attack_context IS NOT NULL AND NOT $3 THEN COALESCE(targets.attack_mode,r.mode) ELSE r.mode END,
        'publicDc',r.public_dc,'deadline',r.deadline,'createdAt',r.created_at,'sessionId',r.session_id,'adjustment',r.adjustment,'recipients',targets.rows,
        '_requestMode',r.mode,'_helpContext',r.help_context,'_helpAttack',r.attack_context)
        || CASE WHEN $3 OR r.public_dc THEN jsonb_build_object('dc',r.dc) ELSE '{}'::jsonb END
        || CASE WHEN targets.concentration THEN jsonb_build_object('reason','concentration') ELSE '{}'::jsonb END
        || CASE WHEN r.attack_context ? 'weaponBonus' THEN jsonb_build_object('weaponDamageBonus',
            COALESCE(r.attack_context #> '{weaponBonus,damage}',r.attack_context #> '{weaponBonus,remaining}')) ELSE '{}'::jsonb END
        || CASE WHEN $3 AND r.attack_context IS NOT NULL THEN jsonb_build_object('attackContext',r.attack_context-'targetName',
            'attackTargetName',r.attack_context->>'targetName') ELSE '{}'::jsonb END
      FROM grimoria.narrative_rolls r CROSS JOIN LATERAL (
        SELECT jsonb_agg(jsonb_build_object('characterId',t.character_id,'name',t.name,'revision',t.revision,'modifier',t.modifier,
            'deliveredAt',t.delivered_at,'readAt',t.opened_at,'sheetRevision',t.sheet_revision,'status',t.effective_status,'total',t.total,
            '_helpModes',t.base_roll_modes,'_helpOwner',t.account_id,'_helpJoined',t.joined_at)
            || CASE WHEN t.help_used IS NOT NULL THEN jsonb_build_object('helpApplied',true) ELSE '{}'::jsonb END
            || CASE WHEN t.effective_mode IS NOT NULL AND ($3 OR r.attack_context IS NULL) THEN jsonb_build_object('mode',t.effective_mode) ELSE '{}'::jsonb END
            || CASE WHEN t.bonus_dice <> '[]'::jsonb THEN jsonb_build_object('bonusDice',t.bonus_dice) ELSE '{}'::jsonb END
            || CASE WHEN t.d20_substitution IS NOT NULL THEN jsonb_build_object('substitutedD20',t.d20_substitution) ELSE '{}'::jsonb END
            || CASE WHEN t.automatic_failure THEN jsonb_build_object('automaticFailure',true,
              'canConfirmAutomaticFailure',t.can_confirm_automatic_failure AND t.effective_status='pending') ELSE '{}'::jsonb END
            || CASE WHEN t.effect_save IS NOT NULL THEN jsonb_build_object('effectSave',true,
              'effectSaveOutcome', CASE t.effect_save_success WHEN true THEN 'ended' WHEN false THEN 'retained' ELSE null END,
              'canResolveEffectSave', $3 AND t.status='answered' AND t.effect_save_success IS NULL
                AND grimoria.effect_save_active(t.campaign_id,t.character_id,r.session_id,t.effect_save)) ELSE '{}'::jsonb END
            || CASE WHEN t.concentration THEN jsonb_build_object('concentrationOutcome',t.concentration_outcome,'concentrationActive',t.concentration_active) ELSE '{}'::jsonb END ||
            CASE WHEN $3 AND t.concentration_trigger='environment' THEN jsonb_build_object('concentrationTrigger','environment') ELSE '{}'::jsonb END ||
            CASE WHEN $3 AND t.attack_active AND t.status='answered' AND t.total IS NOT NULL THEN jsonb_build_object('canResolveAttack',true) ELSE '{}'::jsonb END ||
            CASE WHEN $3 AND t.attack_outcome IS NOT NULL THEN jsonb_build_object('attackOutcome',t.attack_outcome) ELSE '{}'::jsonb END ||
            CASE WHEN $3 AND t.attack_critical_cause IS NOT NULL THEN jsonb_build_object('attackCriticalCause',t.attack_critical_cause) ELSE '{}'::jsonb END ||
            CASE WHEN $3 AND t.status='answered' AND t.can_confirm_automatic_failure THEN jsonb_build_object('suggestedSuccess',false)
            WHEN $3
              AND t.total IS NOT NULL
              AND t.status='answered'
              AND r.dc IS NOT NULL THEN jsonb_build_object('suggestedSuccess',t.total>=r.dc) ELSE '{}'::jsonb END
            ORDER BY t.name,t.character_id) rows,
            bool_or(t.effective_status='pending') pending, bool_or(t.effective_status='answered') answered,
            bool_or(t.concentration) concentration, max(t.effective_mode) attack_mode
            FROM visible t
            WHERE t.roll_id=r.id
            UNION ALL
            SELECT jsonb_build_array(jsonb_build_object('participantId',q.participant_id,'name',q.target_name,
                'revision',q.revision,'modifier',q.modifier,'sheetRevision',null,
                'deliveredAt',q.delivered_at,'readAt',q.opened_at,'status',q.status,'total',q.total,
                'concentrationOutcome',q.outcome,'concentrationActive',q.concentration_active)
                || CASE WHEN q.status='pending' AND q.concentration_active
                    AND q.physical_effects IS NOT NULL THEN jsonb_build_object('_physicalDiceEffects',q.physical_effects) ELSE '{}'::jsonb END
                || CASE WHEN q.recorded_physical_dice IS NOT NULL THEN jsonb_build_object('bonusDice',q.recorded_physical_dice) ELSE '{}'::jsonb END
                || CASE WHEN $3 AND q.trigger='environment' THEN jsonb_build_object('concentrationTrigger','environment') ELSE '{}'::jsonb END
                || CASE WHEN $3 AND q.status='answered' AND q.total IS NOT NULL THEN jsonb_build_object('suggestedSuccess',q.total>=r.dc) ELSE '{}'::jsonb END),
              q.status='pending',q.status='answered',true,NULL::text
            FROM creature_visible q WHERE q.roll_id=r.id
      ) targets
        WHERE r.campaign_id=$1 AND targets.rows IS NOT NULL AND ($5::uuid IS NULL OR r.id=$5) AND (NOT $7 OR targets.pending) AND (NOT $9 OR targets.answered)
        AND ($6::uuid IS NULL OR (r.created_at,r.id)<(SELECT b.created_at,b.id
        FROM grimoria.narrative_rolls b
        WHERE b.id=$6 AND (EXISTS(SELECT FROM visible t WHERE t.roll_id=b.id)
          OR EXISTS(SELECT FROM creature_visible q WHERE q.roll_id=b.id))))
      ORDER BY r.created_at DESC,r.id DESC LIMIT $8"#,
    )
        .bind(campaign)
        .bind(actor.account_id)
        .bind(actor.is_dm)
        .bind(actor.joined_at)
        .bind(id)
        .bind(query.before)
        .bind(query.pending.unwrap_or(false))
        .bind(limit+1)
        .bind(query.answered.unwrap_or(false))
        .bind(actor.membership_epoch)
        .fetch_all(&mut **tx)
        .await?;
    let relevant = items.iter().any(|roll| {
        roll["recipients"].as_array().is_some_and(|rows| {
            rows.iter()
                .any(|p| p["status"] == "pending" && !p["_helpModes"].is_null())
        })
    });
    let help = if relevant {
        HelpEncounter::load(tx, campaign, false).await?
    } else {
        None
    };
    for item in &mut items {
        project_help(item, campaign, actor.is_dm, help.as_ref());
    }
    physical_save_dice::project(tx, campaign, &mut items).await?;
    game::spell_recognition::project(tx, campaign, actor, &mut items).await?;
    let next = if items.len() > limit as usize {
        items.pop();
        items.last().map(|r| r["id"].clone())
    } else {
        None
    };
    if id.is_some() {
        return items.pop().ok_or_else(Problem::missing);
    }
    Ok(json!({"items":items,"nextCursor":next}))
}
fn project_help(item: &mut Value, campaign: Uuid, dm: bool, help: Option<&HelpEncounter>) {
    fn take(item: &mut Value, field: &str) -> Value {
        item.as_object_mut()
            .and_then(|object| object.remove(field))
            .unwrap_or_default()
    }
    let request_mode = take(item, "_requestMode");
    let mode = request_mode.as_str().unwrap_or("normal");
    let context = take(item, "_helpContext");
    let attack = take(item, "_helpAttack");
    let session = item["sessionId"].as_str().and_then(|id| id.parse().ok());
    let kind = item["kind"].as_str().unwrap_or("").to_owned();
    let stat = item["stat"].as_str().map(str::to_owned);
    let mut attack_mode = None;
    if let Some(recipients) = item["recipients"].as_array_mut() {
        for recipient in recipients {
            let modes = take(recipient, "_helpModes");
            let owner = take(recipient, "_helpOwner");
            let joined = take(recipient, "_helpJoined");
            if recipient["status"] != "pending" || modes.is_null() {
                continue;
            }
            let Some(help) = help else {
                continue;
            };
            let Some(owner) = owner.as_str().and_then(|id| id.parse().ok()) else {
                continue;
            };
            let Some(joined) = joined.as_str().and_then(|value| {
                OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339).ok()
            }) else {
                continue;
            };
            let Some(character) = recipient["characterId"]
                .as_str()
                .and_then(|id| id.parse().ok())
            else {
                continue;
            };
            if let Some(id) = help.current(HelpRoll {
                session,
                character,
                epoch: game::membership_epoch(campaign, owner, joined),
                kind: &kind,
                stat: stat.as_deref(),
                check: Some(&context),
                attack: Some(&attack),
            }) {
                recipient["helpId"] = json!(id);
                let selected =
                    effective_mode(mode, true, modes["disadvantage"] == true).unwrap_or(mode);
                if kind == "attack" && !dm {
                    attack_mode = Some(selected);
                } else {
                    recipient["mode"] = json!(selected);
                }
            }
        }
    }
    if let Some(selected) = attack_mode {
        item["mode"] = json!(selected);
    }
}

async fn list(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<Page>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    Ok(Json(
        projected(&mut tx, campaign, &actor, None, &query).await?,
    ))
}
async fn detail(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    Ok(Json(
        projected(&mut tx, campaign, &actor, Some(id), &Page::default()).await?,
    ))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Change {
    pub(super) protocol_version: u32,
    pub(super) command_id: Uuid,
    expected_membership_epoch: Uuid,
    pub(super) expected_revision: i32,
    pub(super) action: String,
    pub(super) total: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) concentration_outcome: Option<game::concentration::Decision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) attack_hit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) attack_critical: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) expected_help_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) expected_physical_dice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    substitution: Option<d20_substitution::Selection>,
}

#[derive(sqlx::FromRow)]
struct LockedTarget {
    owner: Uuid,
    status: String,
    total: Option<i32>,
    revision: i32,
    expired: bool,
    observed_ms: i64,
    automatic_failure: bool,
    effect_save: Option<DbJson<EffectSave>>,
    effect_save_success: Option<bool>,
    session_id: Option<Uuid>,
    dc: Option<i32>,
    attack: bool,
    attack_critical_on_hit: bool,
    attack_outcome: Option<String>,
    attack_observed_visit: Option<i32>,
    attack_critical_cause: Option<String>,
    joined_at: OffsetDateTime,
    roll_kind: String,
    roll_stat: Option<String>,
    request_mode: String,
    help_context: Option<Value>,
    help_attack: Option<Value>,
    base_roll_modes: Option<Value>,
    modifier: Option<f64>,
    effective_mode: Option<String>,
    has_bonus_dice: bool,
    substituted_d20: Option<i16>,
    roller_active: bool,
}

async fn require_creature_roller(tx: &mut Tx<'_>, campaign: Uuid, character: Uuid) -> Result<()> {
    if object::character_effective(tx, campaign, character).await? {
        return Err(Problem::conflict(
            "Il tiro richiede un personaggio in forma di creatura.",
        ));
    }
    Ok(())
}

async fn change(
    State(db): State<PgPool>,
    Path((campaign, id, character)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Change>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    game::require_enrollment(&actor, input.expected_membership_epoch)?;
    let substitute = input.action == "substituteD20";
    if substitute && !actor.is_dm {
        return Err(Problem::forbidden());
    }
    if substitute != input.substitution.is_some() || substitute && input.total.is_some() {
        return Err(Problem::bad(
            "Per sostituire il d20 scegli un risultato già registrato.",
        ));
    }
    if let Some(done) =
        super::combat::creature_focus::change_roll(&mut tx, campaign, id, character, &actor, &input)
            .await?
    {
        tx.commit().await?;
        return Ok(Json(done));
    }
    let physical_answer = matches!(input.action.as_str(), "answer" | "correct");
    // Use the same order as Combat boundaries and damage-driven concentration:
    // campaign concentration lock, encounter/roll, then character sheet.
    if (input.action == "resolveEffectSave" || substitute) && actor.is_dm
        || physical_save_dice::target_save(&mut tx, campaign, id, character).await?
    {
        game::concentration::lock(&mut tx, campaign).await?;
    }
    let physical_attack = if input.action != "cancel" {
        super::combat::hit_reactions::lock_narrative_attack(&mut tx, campaign, id, character)
            .await?
    } else {
        None
    };
    let concentration = game::concentration::lock_roll(&mut tx, campaign, id, character).await?;
    let encounter = super::combat::lock_roll(&mut tx, campaign, id).await?;
    let turn = if let Some(selected) = input.substitution.as_ref() {
        options::require_module_tx(&mut tx, campaign, "character-builder").await?;
        crate::platform::catalog::provenance::ensure_safe(&mut tx, campaign).await?;
        if encounter.is_some() {
            return Err(Problem::conflict(
                "Questa richiesta usa un registro di tiro separato.",
            ));
        }
        d20_substitution::lock_turn(
            &mut tx,
            &actor,
            campaign,
            selected.expected_session_id,
            selected.character_id,
        )
        .await?
    } else {
        None
    };
    let can_consume_help = if matches!(
        input.action.as_str(),
        "answer" | "correct" | "substituteD20"
    ) {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT FROM grimoria.narrative_roll_targets t
            WHERE (t.campaign_id,t.roll_id,t.character_id)=($1,$2,$3) AND t.base_roll_modes IS NOT NULL AND t.status='pending')")
            .bind(campaign).bind(id).bind(character).fetch_one(&mut *tx).await?
    } else {
        false
    };
    let mut help = if can_consume_help {
        HelpEncounter::load(&mut tx, campaign, true).await?
    } else {
        None
    };
    let source = super::narrative::lock_roll_run(&mut tx, campaign, id, character).await?;
    let LockedTarget { owner, status, total, revision, expired, observed_ms, automatic_failure,
        effect_save, effect_save_success, session_id, dc, attack, attack_critical_on_hit,
        attack_outcome, attack_observed_visit, attack_critical_cause, joined_at, roll_kind, roll_stat, request_mode, help_context, help_attack, base_roll_modes,
        modifier, effective_mode: frozen_mode, has_bonus_dice, substituted_d20, roller_active }: LockedTarget=sqlx::query_as(
        "SELECT t.account_id AS owner,t.status,t.total,t.revision,COALESCE(r.deadline<=clock_timestamp(),false) AS expired,
        floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS observed_ms,
        t.automatic_failure,t.effect_save,t.effect_save_success,r.session_id,r.dc,
        r.attack_context IS NOT NULL AS attack,r.attack_critical_on_hit,t.attack_outcome,t.attack_observed_visit,t.attack_critical_cause,
        t.joined_at,r.kind AS roll_kind,r.stat AS roll_stat,r.mode AS request_mode,r.help_context,
        r.attack_context AS help_attack,t.base_roll_modes,t.modifier,t.effective_mode,
        t.bonus_dice <> '[]'::jsonb AS has_bonus_dice,t.d20_substitution AS substituted_d20,
        c.status='active' AND EXISTS(SELECT FROM grimoria.memberships m JOIN grimoria.accounts a ON a.id=m.account_id
          WHERE (m.campaign_id,m.account_id,m.joined_at)=(t.campaign_id,t.account_id,t.joined_at)
          AND m.role='player' AND m.revoked_at IS NULL AND NOT a.suspended) AS roller_active
        FROM grimoria.narrative_roll_targets t JOIN grimoria.narrative_rolls r ON r.id=t.roll_id JOIN grimoria.characters c ON c.id=t.character_id
        WHERE t.campaign_id=$1 AND t.roll_id=$2 AND t.character_id=$3 AND ($4 OR (t.account_id=$5 AND t.joined_at=$6 AND c.status='active' AND c.account_id=$5))
        FOR UPDATE OF t FOR SHARE OF c")
            .bind(campaign)
            .bind(id)
            .bind(character)
            .bind(actor.is_dm)
            .bind(actor.account_id)
            .bind(actor.joined_at)
            .fetch_one(&mut *tx)
            .await?;
    match input.action.as_str() {
        "answer" if !actor.is_dm && input.total.is_some() => (),
        "correct" if actor.is_dm && input.total.is_some() => (),
        "cancel" if actor.is_dm && input.total.is_none() => (),
        "confirmFailure" if actor.is_dm && input.total.is_none() => (),
        "resolveEffectSave" if actor.is_dm && input.total.is_none() => (),
        "resolveAttack" if actor.is_dm && input.total.is_none() && input.attack_hit.is_some() => (),
        "substituteD20" if actor.is_dm => (),
        _ => return Err(Problem::forbidden()),
    }
    if roll_stat.as_deref() == Some("skill.arcana")
        && matches!(
            input.action.as_str(),
            "correct" | "cancel" | "substituteD20"
        )
        && game::spell_recognition::settled(&mut tx, campaign, character, id).await?
    {
        return Err(Problem::conflict(
            "La prova di identificazione è già risolta.",
        ));
    }
    if input.expected_help_id.is_some() && !matches!(input.action.as_str(), "answer" | "correct") {
        return Err(Problem::bad(
            "L’aiuto si conferma insieme al risultato fisico.",
        ));
    }
    if input.expected_physical_dice.is_some() && !physical_answer {
        return Err(Problem::bad(
            "I dadi fisici si confermano insieme al totale del tiro.",
        ));
    }
    if input.concentration_outcome.is_some()
        && !(concentration && actor.is_dm && input.action == "correct")
    {
        return Err(Problem::forbidden());
    }
    if input.action != "resolveAttack"
        && (input.attack_hit.is_some() || input.attack_critical.is_some())
    {
        return Err(Problem::bad(
            "Per dichiarare un colpo usa l’esito dell’attacco.",
        ));
    }
    let meta = game::CommandMeta {
        command_id: input.command_id,
        protocol_version: input.protocol_version,
    };
    if let Some(done) = game::reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "narrative.roll.change",
        &(id, character, &input),
    )
    .await?
    {
        return Ok(Json(done));
    }
    if roll_kind == "save"
        && actor.is_dm
        && matches!(input.action.as_str(), "correct" | "cancel")
        && physical_save_dice::linked_magic_save(&mut tx, campaign, id, character).await?
    {
        return Err(Problem::conflict(
            "Il tiro è già collegato a un lancio confermato.",
        ));
    }
    if input.action != "cancel" && roll_kind != "custom" {
        require_creature_roller(&mut tx, campaign, character).await?;
        if attack {
            if let Some(target) = physical_attack.as_ref() {
                target.require_creature_target()?;
            }
            physical_attack::require_character_target_from_snapshot(
                &mut tx,
                campaign,
                help_attack.as_ref(),
            )
            .await?;
        }
    }
    let session = game::live_session(&mut tx, campaign).await?;
    if attack && input.action != "cancel" && session != session_id {
        return Err(physical_attack::stale());
    }
    if input.action == "resolveAttack" {
        if !attack || input.expected_revision != revision || status != "answered" || total.is_none()
        {
            return Err(physical_attack::stale());
        }
        let hit = input.attack_hit == Some(true);
        if substituted_d20 == Some(1) && hit || substituted_d20 == Some(20) && !hit {
            return Err(Problem::bad(
                "L’esito dell’attacco deve rispettare il d20 naturale sostituito.",
            ));
        }
        let declared_critical = input.attack_critical == Some(true) || substituted_d20 == Some(20);
        if !hit && declared_critical {
            return Err(Problem::bad(
                "Un colpo critico richiede un attacco riuscito.",
            ));
        }
        let (outcome, cause) =
            physical_attack::outcome(hit, attack_critical_on_hit, declared_critical);
        let observed_visit = attack_observed_visit
            .unwrap_or_else(|| physical_attack.as_ref().map_or(0, |attack| attack.visit()));
        let witness = match (&physical_attack, hit) {
            (Some(attack), true) => attack.passive_witness()?,
            _ => None,
        };
        sqlx::query("UPDATE grimoria.narrative_roll_targets SET attack_outcome=$3,attack_critical_cause=$4,
            retaliation_witness=$5,attack_observed_visit=$6,revision=revision+1 WHERE roll_id=$1 AND character_id=$2")
            .bind(id).bind(character).bind(outcome).bind(cause).bind(witness).bind(observed_visit).execute(&mut *tx).await?;
        let offered = match (&physical_attack, hit) {
            (Some(attack), true) => {
                attack
                    .open(&mut tx, id, character, revision + 1, observed_visit)
                    .await?
            }
            _ => false,
        };
        if offered {
            events::changed_for_dms(&mut tx, campaign, "combat.changed").await?;
        } else if attack_outcome.is_some() {
            super::combat::hit_reactions::notify_invalidated(
                &mut tx, campaign, id, character, revision,
            )
            .await?;
        }
        let mut done = json!({"id":id,"revision":revision+1,"attackOutcome":outcome});
        if let Some(cause) = cause {
            done["attackCriticalCause"] = json!(cause);
        }
        let mut audit = done.clone();
        audit["_dmDetails"] = json!(true);
        game::record_event(&mut tx, campaign, &actor, game::GameEvent {
            kind: "narrative.roll.attack_resolved",
            session_id: session,
            character_id: None,
            command_id: Some(meta.command_id),
            before: json!({"attackOutcome":attack_outcome,"attackCriticalCause":attack_critical_cause}),
            after: audit,
            disclosure: None,
        }).await?;
        game::complete(&mut tx, campaign, &actor, &meta, &done).await?;
        super::narrative::changed(&mut tx, campaign, &[], "narrative.rolls").await?;
        tx.commit().await?;
        return Ok(Json(done));
    }
    if input.action == "resolveEffectSave" {
        let linked = effect_save.as_deref().ok_or_else(stale_effect_save)?;
        let session = session
            .filter(|id| Some(*id) == session_id)
            .ok_or_else(stale_effect_save)?;
        if input.expected_revision != revision
            || status != "answered"
            || effect_save_success.is_some()
        {
            return Err(stale_effect_save());
        }
        let active: bool = sqlx::query_scalar("SELECT grimoria.effect_save_active($1,$2,$3,$4)")
            .bind(campaign)
            .bind(character)
            .bind(session)
            .bind(DbJson(linked))
            .fetch_one(&mut *tx)
            .await?;
        if !active {
            return Err(stale_effect_save());
        }
        let success = match (total, dc) {
            (Some(total), Some(dc)) => total >= dc,
            (None, _) if automatic_failure => false,
            _ => return Err(stale_effect_save()),
        };
        resolve_effect_save(
            &mut tx,
            &actor,
            EffectSaveResult {
                campaign,
                character,
                session,
                command: meta.command_id,
                linked,
                success,
            },
        )
        .await?;
        sqlx::query("UPDATE grimoria.narrative_roll_targets SET effect_save_success=$3,revision=revision+1 WHERE roll_id=$1 AND character_id=$2")
            .bind(id).bind(character).bind(success).execute(&mut *tx).await?;
        let done = json!({"id":id,"revision":revision+1,"effectSaveOutcome":if success {"ended"} else {"retained"}});
        game::record_event(
            &mut tx,
            campaign,
            &actor,
            game::GameEvent {
                kind: "narrative.roll.effect_save_resolved",
                session_id: Some(session),
                character_id: Some(character),
                command_id: Some(meta.command_id),
                before: Value::Null,
                after: done.clone(),
                disclosure: None,
            },
        )
        .await?;
        game::complete(&mut tx, campaign, &actor, &meta, &done).await?;
        super::narrative::changed(&mut tx, campaign, &[owner], "narrative.rolls").await?;
        tx.commit().await?;
        return Ok(Json(done));
    }
    if let Some(link) = effect_save.as_ref()
        && input.action != "cancel"
        && effect_save_success.is_none()
    {
        let active: bool =
            sqlx::query_scalar("SELECT COALESCE(grimoria.effect_save_active($1,$2,$3,$4),false)")
                .bind(campaign)
                .bind(character)
                .bind(session_id)
                .bind(link)
                .fetch_one(&mut *tx)
                .await?;
        if !active {
            return Err(stale_effect_save());
        }
    }
    let confirm_failure = input.action == "confirmFailure";
    let can_confirm =
        automatic_failure && source.is_none() && encounter.is_none() && !concentration;
    if confirm_failure && !can_confirm || input.action == "answer" && can_confirm {
        return Err(Problem::conflict(
            "Verifica con Il Dungeon Master l’esito di questo tiro salvezza.",
        ));
    }
    if input.action == "answer" {
        let blocked: bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.narrative_run_effects e JOIN grimoria.narrative_runs r ON r.id=e.run_id
            LEFT JOIN grimoria.narrative_run_audience m ON (m.run_id,m.character_id)=(e.run_id,e.character_id)
            WHERE e.kind='roll' AND (e.output_id,e.character_id)=($1,$2) AND (NOT e.waiting OR m.run_id IS NULL OR r.state->>'status'<>'running'
               OR ((m.projection->'interaction'->>'deadlineAtMs')::bigint <= $3)))")
            .bind(id).bind(character).bind(observed_ms).fetch_one(&mut *tx).await?;
        if blocked {
            return Err(Problem::conflict(
                "L’esperienza non accetta più questa risposta.",
            ));
        }
        notices::allow_communication(&mut tx, campaign).await?;
    }
    if input.expected_revision != revision
        || ((input.action == "answer" || confirm_failure || substitute)
            && (status != "pending" || expired))
        || status == "cancelled"
        || input.action == "correct"
            && substituted_d20.is_some()
            && !(concentration && input.concentration_outcome.is_some() && input.total == total)
    {
        return Err(Problem::conflict(
            "La richiesta è cambiata o è scaduta. Aggiorna la vista.",
        ));
    }
    let next = if input.action == "cancel" {
        "cancelled"
    } else {
        "answered"
    };
    let physical_scope = physical_save_dice::eligible(
        &roll_kind,
        status == "pending" && !expired,
        automatic_failure,
        concentration,
    );
    let consumed_dice =
        if let Some(scope) = physical_scope.filter(|_| physical_answer || substitute) {
            physical_save_dice::confirm(
                &mut tx,
                physical_save_dice::Roll {
                    campaign,
                    roll: id,
                    character,
                    owner,
                    scope,
                },
                input.expected_physical_dice.as_deref(),
            )
            .await?
        } else {
            if input.expected_physical_dice.is_some() {
                return Err(Problem::bad("Questo tiro non conferma altri dadi fisici."));
            }
            Vec::new()
        };
    let (result_total, natural) = if let Some(selected) = input.substitution.as_ref() {
        let context = HelpRoll {
            session: session_id,
            character,
            epoch: game::membership_epoch(campaign, owner, joined_at),
            kind: &roll_kind,
            stat: roll_stat.as_deref(),
            check: help_context.as_ref(),
            attack: help_attack.as_ref(),
        };
        let modifier = d20::modifier(modifier);
        let kind = d20::kind(&roll_kind);
        if !roller_active
            || automatic_failure
            || source.is_some()
            || has_bonus_dice
            || frozen_mode.as_deref().unwrap_or(&request_mode) != "normal"
            || help
                .as_ref()
                .and_then(|help| help.current(context))
                .is_some()
        {
            return Err(Problem::conflict(
                "Questo tiro va risolto al tavolo con i suoi dadi e modificatori.",
            ));
        }
        let (Some(kind), Some(modifier), Some(session), Some(turn)) =
            (kind, modifier, session, turn)
        else {
            return Err(Problem::conflict(
                "Non è disponibile un d20 con modificatore noto e turno effettivo.",
            ));
        };
        if Some(session) != session_id {
            return Err(Problem::conflict(
                "La richiesta appartiene a un’altra sessione.",
            ));
        }
        let natural = d20_substitution::consume(
            &mut tx,
            &actor,
            &d20_substitution::Opportunity {
                campaign,
                session,
                roller: character,
                roll: id,
                kind,
            },
            selected,
            turn,
            meta.command_id,
        )
        .await?;
        (Some(modifier + i32::from(natural)), Some(natural))
    } else {
        (input.total, None)
    };
    let applied_help =
        if status == "pending" && matches!(input.action.as_str(), "answer" | "correct") {
            if let Some(help) = &mut help {
                help.consume(
                    &mut tx,
                    campaign,
                    &actor,
                    meta.command_id,
                    id,
                    HelpRoll {
                        session: session_id,
                        character,
                        epoch: game::membership_epoch(campaign, owner, joined_at),
                        kind: &roll_kind,
                        stat: roll_stat.as_deref(),
                        check: help_context.as_ref(),
                        attack: help_attack.as_ref(),
                    },
                    input.expected_help_id,
                )
                .await?
            } else if input.expected_help_id.is_some() {
                return Err(help::stale());
            } else {
                None
            }
        } else if input.expected_help_id.is_some() {
            return Err(help::stale());
        } else {
            None
        };
    store_result(&mut tx, campaign, id, character, owner, result_total, next).await?;
    if !consumed_dice.is_empty() {
        physical_save_dice::record(&mut tx, id, character, &consumed_dice).await?;
    }
    if let Some(natural) = natural {
        sqlx::query("UPDATE grimoria.narrative_roll_targets SET d20_substitution=$3 WHERE (roll_id,character_id)=($1,$2)")
            .bind(id).bind(character).bind(i16::from(natural)).execute(&mut *tx).await?;
    }
    if let Some(help) = applied_help {
        let effective = effective_mode(
            &request_mode,
            true,
            base_roll_modes.is_some_and(|value| value["disadvantage"] == true),
        );
        sqlx::query("UPDATE grimoria.narrative_roll_targets SET effective_mode=$3,help_used=$4 WHERE roll_id=$1 AND character_id=$2")
            .bind(id).bind(character).bind(effective).bind(help).execute(&mut *tx).await?;
    }
    if attack && attack_outcome.is_some() {
        sqlx::query("UPDATE grimoria.narrative_roll_targets SET attack_outcome=NULL,attack_critical_cause=NULL,retaliation_witness=NULL WHERE roll_id=$1 AND character_id=$2")
            .bind(id).bind(character).execute(&mut *tx).await?;
        super::combat::hit_reactions::notify_invalidated(
            &mut tx, campaign, id, character, revision,
        )
        .await?;
    }
    if input.action == "cancel"
        && let Some(window) = effect_save.as_deref().and_then(|link| link.window)
    {
        sqlx::query("UPDATE grimoria.effect_turn_saves SET status='open' WHERE id=$1 AND character_id=$2 AND status='requested'")
            .bind(window).bind(character).execute(&mut *tx).await?;
    }
    if input.action == "correct" && automatic_failure {
        sqlx::query("UPDATE grimoria.narrative_roll_targets SET automatic_failure=false WHERE roll_id=$1 AND character_id=$2")
            .bind(id).bind(character).execute(&mut *tx).await?;
    }
    if concentration {
        game::concentration::apply_roll(
            &mut tx,
            &actor,
            game::concentration::RollResult {
                campaign,
                roll: id,
                character,
                command: meta.command_id,
                total: result_total,
                decision: input.concentration_outcome,
                was_answered: status == "answered",
            },
        )
        .await?;
    }
    let kind = match input.action.as_str() {
        "answer" => "narrative.roll.answered",
        "correct" => "narrative.roll.corrected",
        "confirmFailure" => "narrative.roll.automatic_failure",
        "substituteD20" => "narrative.roll.d20_substituted",
        _ => "narrative.roll.cancelled",
    };
    game::record_event(
        &mut tx,
        campaign,
        &actor,
        game::GameEvent {
            kind,
            session_id: session,
            character_id: Some(character),
            command_id: Some(meta.command_id),
            before: json!({"status":status,"total":total}),
            after: if confirm_failure {
                json!({"rollId":id,"status":next,"automaticFailure":true})
            } else if let Some(natural) = natural {
                json!({"rollId":id,"status":next,"total":result_total,"substitutedD20":natural})
            } else if !consumed_dice.is_empty() {
                json!({"rollId":id,"status":next,"total":result_total,"physicalDice":consumed_dice})
            } else {
                json!({"rollId":id,"status":next,"total":result_total})
            },
            disclosure: None,
        },
    )
    .await?;
    if let Some(encounter) = encounter {
        super::combat::roll_result(
            &mut tx,
            campaign,
            &actor,
            (encounter, id, character),
            input.total,
            meta.command_id,
        )
        .await?;
    }
    if let Some(source) = source {
        super::narrative::apply_physical_result(
            &mut tx,
            campaign,
            &actor,
            super::narrative::PhysicalResult {
                source,
                character,
                total: input.total,
                revision: revision + 1,
                observed_ms,
                command: meta.command_id,
            },
        )
        .await?;
    }
    let done = json!({"id":id,"revision":revision+1});
    game::complete(&mut tx, campaign, &actor, &meta, &done).await?;
    super::narrative::changed(&mut tx, campaign, &[owner], "narrative.rolls").await?;
    let linked_replacement: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM grimoria.combat_item_attack_replacements WHERE save_roll_id=$1 AND resolution IS NULL)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if linked_replacement {
        super::events::changed_for_dms(&mut tx, campaign, "combat.changed").await?;
    }
    tx.commit().await?;
    Ok(Json(done))
}

async fn store_result(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    id: Uuid,
    character: Uuid,
    owner: Uuid,
    total: Option<i32>,
    next: &str,
) -> Result<()> {
    sqlx::query("UPDATE grimoria.narrative_roll_targets SET total=$3,status=$4,revision=revision+1 WHERE roll_id=$1 AND character_id=$2")
        .bind(id).bind(character).bind(total).bind(next).execute(&mut **tx).await?;
    notices::retire(tx, campaign, owner, "roll", id, false).await
}

/// A DM total entered in the initiative list also resolves the existing physical request.
pub(super) async fn correct_initiative(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &game::GameActor,
    cmd: Uuid,
    link: (Uuid, Uuid),
    total: i32,
) -> Result<()> {
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let (roll, character) = link;
    let target:Option<(Uuid,Option<i32>)>=sqlx::query_as("SELECT account_id,total FROM grimoria.narrative_roll_targets WHERE campaign_id=$1 AND roll_id=$2 AND character_id=$3 AND status<>'cancelled' FOR UPDATE")
        .bind(campaign).bind(roll).bind(character).fetch_optional(&mut **tx).await?;
    if let Some((owner, old)) = target {
        store_result(
            tx,
            campaign,
            roll,
            character,
            owner,
            Some(total),
            "answered",
        )
        .await?;
        let session = game::live_session(tx, campaign).await?;
        game::record_event(
            tx,
            campaign,
            actor,
            game::GameEvent {
                kind: "narrative.roll.corrected",
                session_id: session,
                character_id: Some(character),
                command_id: Some(cmd),
                before: json!({"total":old}),
                after: json!({"rollId":roll,"total":total,"status":"answered"}),
                disclosure: None,
            },
        )
        .await?;
        super::narrative::changed(tx, campaign, &[owner], "narrative.rolls").await?;
    }
    Ok(())
}

async fn read_receipt(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<axum::http::StatusCode> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    if actor.is_dm {
        return Err(Problem::forbidden());
    }
    let actual = projected(&mut tx, campaign, &actor, Some(id), &Page::default()).await?;
    if actual["recipients"][0]["readAt"].is_null() {
        let result = sqlx::query(
        "UPDATE grimoria.notifications SET delivered_at=coalesce(delivered_at,clock_timestamp()),opened_at=clock_timestamp(),
            dismissed_at=CASE WHEN mode IN ('forced_live','forced_dialog') THEN dismissed_at ELSE coalesce(dismissed_at,clock_timestamp()) END
            WHERE campaign_id=$1 AND recipient_id=$2 AND recipient_joined_at=$3 AND target_kind='roll' AND target_id=$4 AND opened_at IS NULL",
    )
            .bind(campaign)
            .bind(actor.account_id)
            .bind(actor.joined_at)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if result.rows_affected() > 0 {
            super::narrative::changed(&mut tx, campaign, &[actor.account_id], "narrative.rolls")
                .await?;
        }
    }
    tx.commit().await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}
pub(super) async fn retire_run_rolls(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    account: Uuid,
    character: Uuid,
    rolls: &[Uuid],
) -> Result<()> {
    if rolls.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE grimoria.narrative_roll_targets SET status='cancelled', revision=revision+1
        WHERE character_id=$1 AND roll_id=ANY($2) AND status='pending'",
    )
    .bind(character)
    .bind(rolls)
    .execute(&mut **tx)
    .await?;
    for id in rolls {
        notices::retire(tx, campaign, account, "roll", *id, false).await?;
    }
    super::narrative::changed(tx, campaign, &[account], "narrative.rolls").await?;
    Ok(())
}
