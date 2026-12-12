use super::*;
use crate::platform::combat;

pub(super) async fn requires_attestation(
    tx: &mut Tx<'_>,
    release: Uuid,
    source: &EntryRef,
) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM grimoria.catalog_entries e
         WHERE (e.release_id,e.entry_id,e.revision)=($1,$2,$3)
           AND e.entry#>>'{data,transformation,concentrationCompletion}'='untilDispelled')",
    )
    .bind(release)
    .bind(&source.entry_id)
    .bind(source.revision)
    .fetch_one(&mut **tx)
    .await?)
}

pub(in crate::platform::game) async fn form_completion(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    concentration: Uuid,
) -> Result<Option<Value>> {
    let duration: Option<Value> = sqlx::query_scalar(
        "SELECT c.preview#>'{option,duration}' FROM grimoria.character_concentrations f
         JOIN grimoria.catalog_entries e ON (e.release_id,e.entry_id,e.revision)=
             (f.release_id,f.entry_id,f.source_revision)
         JOIN grimoria.magic_casts c ON (c.campaign_id,c.character_id,c.spell_release_id)=
             (f.campaign_id,f.character_id,f.release_id)
             AND c.preview->>'concentrationAfter'=f.id::text
             AND c.selection#>>'{spell,entryId}'=f.entry_id
             AND c.selection#>>'{spell,revision}'=f.source_revision::text
         WHERE f.campaign_id=$1 AND f.character_id=$2 AND f.id=$3 AND f.ended_at IS NULL
           AND c.status IN ('confirmed','resolved')
           AND e.entry#>>'{data,transformation,concentrationCompletion}'='untilDispelled'",
    )
    .bind(campaign)
    .bind(character)
    .bind(concentration)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(duration.map(|duration| {
        json!({"amount":duration["amount"],"unit":duration["unit"],"rounds":rounds(&duration)})
    }))
}

/// Called with the campaign concentration lock, associated encounter locks and caster sheet lock.
pub(in crate::platform::game) async fn complete_form(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    end: End,
    maintained_rounds: u32,
    confirmed_at_table: bool,
) -> Result<(Uuid, Uuid)> {
    let completion = form_completion(tx, end.campaign, end.character, end.id)
        .await?
        .ok_or_else(stale)?;
    let rounds = completion["rounds"]
        .as_u64()
        .ok_or_else(Problem::internal)?;
    if !confirmed_at_table || u64::from(maintained_rounds) < rounds {
        return Err(Problem::bad(
            "Attesta la durata completa della concentrazione, mantenuta senza interruzioni.",
        ));
    }
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM grimoria.concentration_checks q
         JOIN grimoria.narrative_roll_targets t ON (t.roll_id,t.character_id)=(q.roll_id,q.character_id)
         WHERE q.campaign_id=$1 AND q.character_id=$2 AND q.concentration_id=$3
           AND q.outcome IS NULL AND t.status IN ('pending','answered'))",
    )
    .bind(end.campaign)
    .bind(end.character)
    .bind(end.id)
    .fetch_one(&mut **tx)
    .await?;
    if pending {
        return Err(Problem::conflict(
            "Risolvi le prove di concentrazione ancora in corso.",
        ));
    }
    let mut stabilized = stabilize_sheets(tx, &end).await?;
    stabilized.extend(combat::stabilize_concentration_forms(tx, end.campaign, end.id).await?);
    stabilized.extend(combat::object_form::stabilize(tx, end.campaign, end.id).await?);
    let [effect] = stabilized.as_slice() else {
        return Err(Problem::conflict(
            "Verifica l’effetto ancora attivo sul destinatario.",
        ));
    };
    let event = record_event(
        tx,
        end.campaign,
        actor,
        GameEvent {
            kind: "character.form_concentration_completed",
            session_id: end.session,
            character_id: Some(end.character),
            command_id: Some(end.command),
            before: json!({"concentrationId":end.id}),
            after: json!({"effectId":effect,"maintainedRounds":maintained_rounds,"untilDispelled":true}),
            disclosure: None,
        },
    )
    .await?;
    finish(tx, actor, end).await?.ok_or_else(stale)?;
    Ok((event, *effect))
}

async fn stabilize_sheets(tx: &mut Tx<'_>, end: &End) -> Result<Vec<Uuid>> {
    let affected: Vec<(Uuid, Uuid, Value, Uuid)> = sqlx::query_as(
        "SELECT character_id,account_id,state,(state#>>'{transformation,effectId}')::uuid
         FROM grimoria.character_sheets WHERE campaign_id=$1
           AND state#>>'{transformation,effectId}' IS NOT NULL
           AND state->'effects' @> jsonb_build_array(jsonb_build_object('concentrationId',$2::text))
         ORDER BY character_id FOR UPDATE",
    )
    .bind(end.campaign)
    .bind(end.id)
    .fetch_all(&mut **tx)
    .await?;
    let mut stabilized = Vec::new();
    for (character, owner, mut state, effect) in affected {
        if !super::super::effects::stabilize_form(&mut state, "effects", end.id, effect)? {
            continue;
        }
        sqlx::query(
            "UPDATE grimoria.character_sheets SET state=$3, revision=revision+$4, updated_at=clock_timestamp()
             WHERE campaign_id=$1 AND character_id=$2",
        )
        .bind(end.campaign)
        .bind(character)
        .bind(DbJson(state))
        .bind(i32::from(character != end.character))
        .execute(&mut **tx)
        .await?;
        if character != end.character {
            changed_for_character(tx, end.campaign, owner, "character.sheet_changed").await?;
        }
        stabilized.push(effect);
    }
    Ok(stabilized)
}
