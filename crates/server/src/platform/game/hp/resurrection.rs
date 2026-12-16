use super::*;
use crate::platform::builder::storage::append_history;
use crate::platform::game::{effects::exhaustion, require_session};

const EVENT: &str = "character.resurrected";

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route(
        "/api/v1/campaigns/{campaign}/characters/{character}/hp/resurrection",
        post(command),
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Capacity {
    maximum: u32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    blocked_by_exhaustion: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    exhaustion_level_after: Option<u8>,
}

pub(super) fn capacity(context: &HpContext<'_>) -> Result<Option<Capacity>> {
    if !context.actor.is_dm || context.life.state != life::State::Finalized {
        return Ok(None);
    }
    let mut state = json!({});
    if let Some(rows) = context.state.get("effects") {
        state["effects"] = rows.clone();
    }
    let previous = exhaustion::level(&state)?;
    exhaustion::recover_at_resurrection(&mut state)?;
    let exhaustion_after = exhaustion::level(&state)?;
    Ok(Some(Capacity {
        maximum: exhaustion::maximum(context.base_maximum, state.get("effects"))?,
        blocked_by_exhaustion: exhaustion_after == Some(6),
        exhaustion_level_after: if previous.is_some() {
            Some(exhaustion_after.unwrap_or(0))
        } else {
            None
        },
    }))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_session_id: Option<Uuid>,
    expected_revision: i32,
    hit_points: u32,
    circumstance: String,
}

async fn command(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Input>,
) -> Result<Json<Value>> {
    let mut context = HpContext::open(&pool, &headers, campaign, character, true).await?;
    if !context.actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_enrollment(&context.actor, input.expected_membership_epoch)?;
    let session_id = require_session(&mut context.tx, campaign, input.expected_session_id).await?;
    let meta = CommandMeta {
        protocol_version: input.protocol_version,
        command_id: input.command_id,
    };
    if let Some(done) = reserve(
        &mut context.tx,
        campaign,
        &context.actor,
        &meta,
        EVENT,
        &(character, &input),
    )
    .await?
    {
        context.tx.commit().await?;
        return Ok(Json(done));
    }
    if context.life.state != life::State::Finalized || context.character.active {
        return Err(Problem::conflict(
            "La resurrezione richiede una morte già confermata.",
        ));
    }
    context.require_revision(input.expected_revision)?;
    let circumstance = input.circumstance.trim();
    if circumstance.is_empty() || circumstance.chars().count() > 400 {
        return Err(Problem::bad(
            "Indica la circostanza della resurrezione in massimo 400 caratteri.",
        ));
    }
    let DbJson(mut state): DbJson<Value> = sqlx::query_scalar(
        "SELECT state FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut *context.tx)
    .await?;
    let exhaustion_before = exhaustion::level(&state)?;
    exhaustion::recover_at_resurrection(&mut state)?;
    if exhaustion::level(&state)? == Some(6) {
        return Err(Problem::conflict(
            "Attesta la risoluzione necessaria sul pannello Effetti per ridurre l’Esaurimento fatale.",
        ));
    }
    let maximum = exhaustion::maximum(context.base_maximum, state.get("effects"))?;
    if input.hit_points == 0 || input.hit_points > maximum {
        return Err(Problem::bad(&format!(
            "Indica i PF di ritorno fra 1 e {maximum}."
        )));
    }
    let changed = sqlx::query(
        "UPDATE grimoria.characters c SET status='active'
         WHERE (c.campaign_id,c.id)=($1,$2) AND c.status='archived' AND EXISTS (
           SELECT FROM grimoria.memberships m JOIN grimoria.accounts a ON a.id=m.account_id
           WHERE (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
             AND m.revoked_at IS NULL AND NOT a.suspended
         )",
    ).bind(campaign).bind(character).execute(&mut *context.tx).await.map_err(|error| {
        if error.as_database_error().and_then(|error| error.constraint()) == Some("characters_one_active") {
            Problem::conflict("Il giocatore ha già un personaggio attivo. Libera il posto prima di riattivare questa scheda.")
        } else {
            error.into()
        }
    })?;
    if changed.rows_affected() != 1 {
        return Err(Problem::conflict(
            "La scheda archiviata deve appartenere a un membro attivo.",
        ));
    }
    sqlx::query(
        "UPDATE grimoria.character_sheet_lifecycle SET death_state='alive',stable=false,
                death_save_successes=0,death_save_failures=0 WHERE character_id=$1",
    )
    .bind(character)
    .execute(&mut *context.tx)
    .await?;
    // Characters archived before this command existed can retain pre-death attunements.
    super::super::inventory::end_attunements_on_death(
        &mut context.tx,
        campaign,
        character,
        context.character.account_id,
    )
    .await?;
    super::super::effects::prune_item_control_effects(
        &mut context.tx,
        campaign,
        character,
        &mut state,
    )
    .await?;
    let restored = HitPoints {
        current: input.hit_points,
        maximum,
        temporary: 0,
    };
    state["hitPoints"]["current"] = json!(restored.current);
    state["hitPoints"]["temporary"] = json!(0);
    let exhaustion_after = exhaustion::level(&state)?;
    let revision: i32 = sqlx::query_scalar(
        "UPDATE grimoria.character_sheets SET state=$3,revision=revision+1,updated_at=clock_timestamp()
         WHERE campaign_id=$1 AND character_id=$2 RETURNING revision",
    ).bind(campaign).bind(character).bind(DbJson(state)).fetch_one(&mut *context.tx).await?;
    let before = json!({"deathState":"finalized","hitPoints":context.hit_points,"exhaustionLevel":exhaustion_before});
    let after = json!({"deathState":"alive","hitPoints":restored,"exhaustionLevel":exhaustion_after,
        "circumstance":circumstance});
    let event_id = record_event(
        &mut context.tx,
        campaign,
        &context.actor,
        GameEvent {
            kind: EVENT,
            session_id,
            character_id: Some(character),
            command_id: Some(meta.command_id),
            before: before.clone(),
            after: after.clone(),
            disclosure: None,
        },
    )
    .await?;
    append_history(
        &mut context.tx,
        campaign,
        character,
        revision,
        context.actor.account_id,
        EVENT,
        json!({"before":before,"after":after,"gameEventId":event_id}),
    )
    .await?;
    let result = json!({"revision":revision,"eventId":event_id,"commandId":meta.command_id,
         "hitPoints":restored,"exhaustionLevel":exhaustion_after});
    complete(&mut context.tx, campaign, &context.actor, &meta, &result).await?;
    changed_for_character(
        &mut context.tx,
        campaign,
        context.character.account_id,
        "character.sheet_changed",
    )
    .await?;
    context.tx.commit().await?;
    Ok(Json(result))
}
