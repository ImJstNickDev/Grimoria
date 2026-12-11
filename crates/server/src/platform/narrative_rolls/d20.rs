use super::{Page, Problem, Result, Tx, begin, projected};
use crate::platform::{
    catalog::provenance,
    game::{
        d20_substitution::{self, Opportunity, RollKind},
        live_session,
    },
    options,
};
use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn kind(value: &str) -> Option<RollKind> {
    match value {
        "ability" | "skill" => Some(RollKind::AbilityCheck),
        "save" => Some(RollKind::SavingThrow),
        "attack" => Some(RollKind::AttackRoll),
        _ => None,
    }
}

pub(super) fn modifier(value: Option<f64>) -> Option<i32> {
    value
        .filter(|value| {
            value.fract() == 0.0
                && *value >= f64::from(i32::MIN)
                && *value <= f64::from(i32::MAX - 20)
        })
        .map(|value| value as i32)
}

async fn excluded(tx: &mut Tx<'_>, campaign: Uuid, roll: Uuid, roller: Uuid) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM grimoria.narrative_run_effects e
                WHERE e.kind='roll' AND (e.output_id,e.character_id)=($2,$3))
             OR EXISTS(SELECT FROM grimoria.concentration_checks q
                WHERE (q.campaign_id,q.roll_id,q.character_id)=($1,$2,$3))
             OR EXISTS(SELECT FROM grimoria.narrative_roll_targets t JOIN grimoria.narrative_rolls r ON r.id=t.roll_id
                 WHERE (t.campaign_id,t.roll_id,t.character_id)=($1,$2,$3)
                 AND (t.effect_save IS NOT NULL OR r.deadline<=clock_timestamp()))",
    ).bind(campaign).bind(roll).bind(roller).fetch_one(&mut **tx).await?)
}

pub(super) async fn options(
    State(db): State<PgPool>,
    headers: HeaderMap,
    Path((campaign, roll, roller)): Path<(Uuid, Uuid, Uuid)>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = begin(&db, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    options::require_module_tx(&mut tx, campaign, "character-builder").await?;
    provenance::ensure_safe(&mut tx, campaign).await?;
    let request = projected(&mut tx, campaign, &actor, Some(roll), &Page::default()).await?;
    let target = request["recipients"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["characterId"] == json!(roller))
        .ok_or_else(Problem::missing)?;
    let Some(kind) = request["kind"].as_str().and_then(kind) else {
        return Ok(Json(
            json!({"candidates":[],"unavailableReason":"Tipo di tiro da risolvere al tavolo."}),
        ));
    };
    let Some(session) = live_session(&mut tx, campaign).await? else {
        return Ok(Json(
            json!({"candidates":[],"unavailableReason":"Serve una sessione attiva."}),
        ));
    };
    if target["status"] != "pending"
        || target["automaticFailure"] == true
        || request["sessionId"] != json!(session)
        || excluded(&mut tx, campaign, roll, roller).await?
    {
        return Ok(Json(
            json!({"candidates":[],"unavailableReason":"La richiesta non ammette una scelta prima del tiro."}),
        ));
    }
    if target["mode"].as_str().or(request["mode"].as_str()) != Some("normal")
        || target["bonusDice"]
            .as_array()
            .is_some_and(|dice| !dice.is_empty())
        || modifier(target["modifier"].as_f64()).is_none()
    {
        return Ok(Json(
            json!({"candidates":[],"unavailableReason":"Vantaggio, svantaggio, altri dadi o modificatori da verificare restano al tavolo."}),
        ));
    }
    let candidates = d20_substitution::candidates(
        &mut tx,
        &actor,
        &Opportunity {
            campaign,
            session,
            roller,
            roll,
            kind,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"candidates":candidates,"sessionId":session})))
}
