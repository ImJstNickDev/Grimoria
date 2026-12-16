use super::{
    DbJson, Problem, Result, Tx, Value, json, model::uid, physical_save_dice, rules::Context,
};
use crate::platform::game::effects::combat::{EffectSave, Effects, stale_effect_save};
use uuid::Uuid;

pub(super) async fn record_boundary(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participants: &[Value],
    members: &[Uuid],
) -> Result<()> {
    let acting: Vec<_> = participants
        .iter()
        .filter_map(|row| {
            uid(row, "id")
                .filter(|id| members.contains(id))
                .map(|id| (id, row))
        })
        .collect();
    let characters: Vec<_> = acting
        .iter()
        .filter_map(|(_, row)| uid(row, "characterId"))
        .collect();
    let records: Vec<(Uuid, Value)> = if characters.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            "SELECT character_id,state->'effects' FROM grimoria.character_sheets
             WHERE campaign_id=$1 AND character_id=ANY($2)
               AND (state#>'{transformation,object}' IS NULL OR state#>'{transformation,suspended}' IS NOT NULL)
               AND jsonb_path_exists(state,'$.effects[*].lifecycle.endOnSave ? (@.type() == \"object\")')
             FOR SHARE",
        )
        .bind(context.campaign)
        .bind(&characters)
        .fetch_all(&mut **tx)
        .await?
    };
    let mut created = Vec::new();
    for (participant, row) in acting {
        if row["dead"] == true || crate::platform::game::transformation::object::is_effective(row) {
            continue;
        }
        let character = uid(row, "characterId");
        let effects = if let Some(character) = character {
            records
                .iter()
                .find(|(id, _)| *id == character)
                .map(|(_, effects)| effects)
        } else {
            row.get("ruleEffects")
        };
        let effects = Effects::read(effects)?;
        created.extend(effects.turn_saves().map(|link| {
            json!({"participant":participant,"character_id":character,"effect":link.effect_id,"link":link})
        }));
    }
    let affected: Vec<Uuid> = sqlx::query_scalar("WITH obsolete AS (
        UPDATE grimoria.effect_turn_saves SET status='obsolete'
         WHERE encounter_id=$1 AND participant_id=ANY($2) AND visit<$3 AND status IN ('open','requested')
         RETURNING character_id
    ), created AS (
    INSERT INTO grimoria.effect_turn_saves(encounter_id,participant_id,character_id,effect_id,visit,link)
    SELECT $1,participant,character_id,effect,$3,link
      FROM jsonb_to_recordset($4) AS candidate(participant uuid,character_id uuid,effect uuid,link jsonb)
     ON CONFLICT(encounter_id,participant_id,effect_id,visit) DO NOTHING
    ) SELECT DISTINCT c.account_id FROM obsolete o JOIN grimoria.characters c ON c.id=o.character_id")
        .bind(context.encounter).bind(members).bind(context.frontier).bind(DbJson(created))
        .fetch_all(&mut **tx).await?;
    refresh_affected(tx, context.campaign, &affected).await?;
    Ok(())
}

pub(super) async fn close(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    participant: Option<Uuid>,
) -> Result<()> {
    let affected: Vec<Uuid> = sqlx::query_scalar(
        "WITH obsolete AS (
            UPDATE grimoria.effect_turn_saves SET status='obsolete'
            WHERE encounter_id=$1 AND ($2::uuid IS NULL OR participant_id=$2)
              AND status IN ('open','requested') RETURNING character_id
        ) SELECT DISTINCT c.account_id FROM obsolete o JOIN grimoria.characters c ON c.id=o.character_id",
    ).bind(context.encounter).bind(participant).fetch_all(&mut **tx).await?;
    refresh_affected(tx, context.campaign, &affected).await
}

async fn refresh_affected(tx: &mut Tx<'_>, campaign: Uuid, accounts: &[Uuid]) -> Result<()> {
    if accounts.is_empty() {
        return Ok(());
    }
    crate::platform::narrative::changed(tx, campaign, accounts, "narrative.rolls").await?;
    crate::platform::narrative::changed(tx, campaign, accounts, "narrative.notices").await
}

async fn character_encounter(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
) -> Result<Option<(Uuid, Uuid)>> {
    Ok(sqlx::query_as(
        "SELECT e.id,(p->>'id')::uuid FROM grimoria.combat_encounters e
         CROSS JOIN LATERAL jsonb_array_elements(e.state->'participants') p
         WHERE e.campaign_id=$1 AND e.ended_at IS NULL AND p->>'characterId'=$2",
    )
    .bind(campaign)
    .bind(character.to_string())
    .fetch_optional(&mut **tx)
    .await?)
}

pub(in crate::platform) async fn claim(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    effect: &EffectSave,
    expected: Option<Uuid>,
) -> Result<Option<Uuid>> {
    let Some((encounter, participant)) = character_encounter(tx, campaign, character).await? else {
        if expected.is_some() {
            return Err(stale_effect_save());
        }
        return Ok(None);
    };
    let window: Option<Uuid> = sqlx::query_scalar(
        "UPDATE grimoria.effect_turn_saves SET status='requested'
         WHERE encounter_id=$1 AND participant_id=$2 AND effect_id=$3 AND link=$4 AND id=$5 AND status='open'
         RETURNING id",
    )
    .bind(encounter)
    .bind(participant)
    .bind(effect.effect_id)
    .bind(DbJson(effect))
    .bind(expected)
    .fetch_optional(&mut **tx)
    .await?;
    window.map(Some).ok_or_else(|| {
        Problem::conflict(
            "Attendi un fine turno effettivo del bersaglio prima di richiedere questo tiro.",
        )
    })
}

pub(in crate::platform) async fn available_character(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
) -> Result<Option<Vec<(Uuid, Uuid)>>> {
    let Some((encounter, participant)) = character_encounter(tx, campaign, character).await? else {
        return Ok(None);
    };
    Ok(Some(
        sqlx::query_as(
            "SELECT effect_id,id FROM grimoria.effect_turn_saves
         WHERE encounter_id=$1 AND participant_id=$2 AND status='open'",
        )
        .bind(encounter)
        .bind(participant)
        .fetch_all(&mut **tx)
        .await?,
    ))
}

pub(in crate::platform) async fn consume_character(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    window: Uuid,
) -> Result<()> {
    let changed = sqlx::query(
        "UPDATE grimoria.effect_turn_saves w SET status='resolved'
         FROM grimoria.combat_encounters e
         WHERE w.id=$1 AND w.encounter_id=e.id AND e.campaign_id=$2 AND w.character_id=$3
           AND w.status='requested' AND e.ended_at IS NULL AND e.state->'participants' @>
               jsonb_build_array(jsonb_build_object('id',w.participant_id))",
    )
    .bind(window)
    .bind(campaign)
    .bind(character)
    .execute(&mut **tx)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(stale_effect_save());
    }
    Ok(())
}

pub(super) async fn creature_windows(
    tx: &mut Tx<'_>,
    context: &Context<'_>,
    member: &Value,
    effects: &Effects,
) -> Result<Vec<Value>> {
    if effects.turn_saves().next().is_none() {
        return Ok(Vec::new());
    }
    let participant = uid(member, "id").ok_or_else(Problem::internal)?;
    let open: Vec<(Uuid, i32, DbJson<EffectSave>)> = sqlx::query_as(
        "SELECT id,visit,link FROM grimoria.effect_turn_saves
         WHERE encounter_id=$1 AND participant_id=$2 AND character_id IS NULL AND status='open'
         ORDER BY visit,id",
    )
    .bind(context.encounter)
    .bind(participant)
    .fetch_all(&mut **tx)
    .await?;
    let mut windows = Vec::new();
    for (id, visit, DbJson(link)) in open {
        if effects.save_for(link.effect_id).as_ref() != Some(&link) {
            continue;
        }
        let offer = physical_save_dice::projection(
            tx,
            member,
            physical_save_dice::Subject {
                context,
                participant,
                ability: link.ability,
                origin: physical_save_dice::Origin::EffectWindow(id),
            },
        )
        .await?;
        windows.push(json!({"id":id,"visit":visit,"effectId":link.effect_id,
            "ability":link.ability,"physicalSaveOffer":offer}));
    }
    Ok(windows)
}

pub(super) async fn lock_creature(
    tx: &mut Tx<'_>,
    encounter: Uuid,
    participant: Uuid,
    window: Uuid,
    effects: &Effects,
) -> Result<EffectSave> {
    let link: DbJson<EffectSave> = sqlx::query_scalar(
        "SELECT link FROM grimoria.effect_turn_saves
         WHERE id=$1 AND encounter_id=$2 AND participant_id=$3 AND character_id IS NULL AND status='open'
         FOR UPDATE",
    ).bind(window).bind(encounter).bind(participant)
     .fetch_optional(&mut **tx).await?.ok_or_else(stale_effect_save)?;
    if effects.save_for(link.effect_id).as_ref() != Some(&link.0) {
        return Err(stale_effect_save());
    }
    Ok(link.0)
}

pub(super) async fn complete_creature(
    tx: &mut Tx<'_>,
    window: Uuid,
    dc: Option<i32>,
    total: Option<i32>,
) -> Result<()> {
    let updated = sqlx::query(
        "UPDATE grimoria.effect_turn_saves SET dc=$2,total=$3,status='resolved'
         WHERE id=$1 AND status='open'",
    )
    .bind(window)
    .bind(dc)
    .bind(total)
    .execute(&mut **tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(stale_effect_save());
    }
    Ok(())
}
