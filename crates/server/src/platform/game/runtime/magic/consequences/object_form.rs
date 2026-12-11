use super::*;
use transformation::reselection::Size;

struct ObjectTarget {
    id: Uuid,
    maximum_challenge: f64,
}

fn object(cast: &Cast) -> Option<ObjectTarget> {
    let profile = cast.spell_data.as_ref()?.get("objectToCreature")?;
    if profile["initiative"].as_str()? != "afterController" {
        return None;
    }
    let maximum_challenge = match profile.get("maximumChallenge") {
        Some(value) => value
            .as_f64()
            .filter(|value| (0.0..=30.0).contains(value))?,
        None => 9.0,
    };
    match cast.selection.targets.as_slice() {
        [Target::Object { id }] => Some(ObjectTarget {
            id: *id,
            maximum_challenge,
        }),
        _ => None,
    }
}

pub(super) async fn options(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    id: Uuid,
    cast: &Cast,
) -> Result<Option<Value>> {
    let Some(target) = object(cast) else {
        return Ok(None);
    };
    let mut result = json!({"objectId":target.id,"available":false});
    let used: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT FROM grimoria.combat_summons WHERE cast_id=$1)")
            .bind(id)
            .fetch_one(&mut **tx)
            .await?;
    if used {
        result["applied"] = json!(true);
        return Ok(Some(result));
    }
    if let Some(combat) = AbilityCombat::read(tx, campaign, cast.character_id, actor, false).await?
        && let Some(row) = inventory::object_form::targets(tx, campaign, actor, cast.character_id)
            .await?
            .into_iter()
            .find(|row| row["id"] == target.id.to_string())
    {
        let (encounter, revision) = combat.encounter_version();
        result = json!({"objectId":target.id,"name":row["name"],"objectRevision":row["revision"],
            "encounterId":encounter,"encounterRevision":revision,"available":true});
    }
    Ok(Some(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    size: Size,
    #[serde(default)]
    q: String,
}

pub(super) async fn forms(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Query(input): Query<Search>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    let session = live_session(&mut tx, campaign)
        .await?
        .ok_or_else(Problem::missing)?;
    let cast = read(&mut tx, campaign, id, session).await?;
    let target = object(&cast).ok_or_else(Problem::missing)?;
    if !cast.available(&mut tx, campaign).await? {
        return Err(Problem::missing());
    }
    if input.q.chars().count() > 80 {
        return Err(Problem::bad(
            "La ricerca può contenere al massimo 80 caratteri.",
        ));
    }
    let definition = cast.transformation.as_ref().ok_or_else(Problem::missing)?;
    let forms = definition
        .0
        .object_forms(
            &mut tx,
            campaign,
            input.size,
            target.maximum_challenge,
            input.q.trim(),
        )
        .await?;
    tx.commit().await?;
    Ok(Json(json!({"forms":forms})))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Apply {
    protocol_version: u32,
    command_id: Uuid,
    expected_membership_epoch: Uuid,
    expected_session_id: Uuid,
    cast_revision: i32,
    encounter_id: Uuid,
    encounter_revision: i32,
    object_id: Uuid,
    object_revision: i32,
    size: Size,
    form: EntryRef,
    distance_feet: u32,
    confirmed_at_table: bool,
}

pub(super) async fn apply(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<Apply>,
) -> Result<Json<Value>> {
    let (mut tx, actor) = context(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::forbidden());
    }
    require_enrollment(&actor, input.expected_membership_epoch)?;
    let session = input.expected_session_id;
    require_session(&mut tx, campaign, Some(session)).await?;
    concentration::lock(&mut tx, campaign).await?;
    inventory::lock_campaign(&mut tx, campaign, true).await?;
    let meta = CommandMeta {
        command_id: input.command_id,
        protocol_version: input.protocol_version,
    };
    if let Some(receipt) = reserve(
        &mut tx,
        campaign,
        &actor,
        &meta,
        "magic.object_transformed",
        &(id, &input),
    )
    .await?
    {
        tx.commit().await?;
        return Ok(Json(receipt));
    }
    let cast = read(&mut tx, campaign, id, session).await?;
    let revision: i32 =
        sqlx::query_scalar("SELECT revision FROM grimoria.magic_casts WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    let target = object(&cast).ok_or_else(stale)?;
    if target.id != input.object_id
        || cast.revision != revision
        || input.cast_revision != revision
        || cast
            .encounter_id
            .is_some_and(|encounter| encounter != input.encounter_id)
        || !cast.available(&mut tx, campaign).await?
    {
        return Err(stale());
    }
    if !input.confirmed_at_table {
        return Err(Problem::bad(
            "Attesta un oggetto visibile e libero a terra, non magico, con spazio per la forma.",
        ));
    }
    let range = cast
        .preview
        .pointer("/option/range/feet")
        .and_then(Value::as_f64)
        .filter(|value| *value >= 0.0 && *value <= f64::from(u32::MAX))
        .ok_or_else(stale)? as u32;
    let origin = cast.ongoing_spell_origin(&mut tx, campaign).await?;
    let mut receipt = combat::object_form::materialize(
        &mut tx,
        &actor,
        combat::object_form::Form {
            campaign,
            caster: cast.character_id,
            cast: id,
            source: &cast.selection.spell,
            release: cast.spell_release_id.ok_or_else(stale)?,
            concentration: cast.concentration_id()?.ok_or_else(stale)?,
            encounter: input.encounter_id,
            session,
            expected_revision: input.encounter_revision,
            item: input.object_id,
            item_revision: input.object_revision,
            size: input.size,
            maximum_challenge: target.maximum_challenge,
            appearance: &input.form,
            range_feet: range,
            distance_feet: input.distance_feet,
            command: meta.command_id,
            origin,
        },
    )
    .await?;
    receipt["commandId"] = json!(meta.command_id);
    complete(&mut tx, campaign, &actor, &meta, &receipt).await?;
    tx.commit().await?;
    Ok(Json(receipt))
}
