//! A qualified cast consumes one opportunity to remove a versioned reduction.

use std::collections::BTreeMap;

use super::*;
use crate::platform::{builder::storage::append_history, game::effects::rest_reduction};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Selection {
    effect_id: Uuid,
    target_touched: bool,
    equivalence_note: Option<String>,
}

pub(super) fn qualified(data: &Value) -> bool {
    data["restoresReduction"] == json!({"version":1})
        && data["range"]["kind"] == "touch"
        && data["duration"]["kind"] == "instantaneous"
        && data["concentration"] != true
}

pub(super) async fn options(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    cast: &Cast,
    recipients: &[RecipientRow],
) -> Result<BTreeMap<Uuid, Vec<rest_reduction::MagicRemedy>>> {
    let Some(release) = cast.spell_release_id else {
        return Ok(BTreeMap::new());
    };
    let characters: Vec<_> = recipients
        .iter()
        .filter(|row| !row.applied)
        .map(|row| row.character_id)
        .collect();
    let states: Vec<(Uuid, Value)> = sqlx::query_as(
        "SELECT character_id,state FROM grimoria.character_sheets WHERE campaign_id=$1
         AND character_id=ANY($2) AND jsonb_array_length(coalesce(state->'effects','[]')) > 0",
    )
    .bind(campaign)
    .bind(characters)
    .fetch_all(&mut **tx)
    .await?;
    let mut options = BTreeMap::new();
    for (character, state) in states {
        let remedies = rest_reduction::magic_remedies(
            tx,
            campaign,
            character,
            &state,
            &cast.selection.spell,
            release,
        )
        .await?;
        if !remedies.is_empty() {
            options.insert(character, remedies);
        }
    }
    Ok(options)
}

pub(super) async fn apply(
    tx: &mut Tx<'_>,
    actor: &GameActor,
    cast: &effects::CastEffect<'_>,
    sheet: &LockedSheet,
    selection: &Selection,
) -> Result<i32> {
    if !selection.target_touched || cast.duration.is_some() || cast.concentration.is_some() {
        return Err(Problem::bad(
            "Attesta il contatto con il personaggio da ripristinare.",
        ));
    }
    let remedy = rest_reduction::magic_remedies(
        tx,
        cast.campaign,
        cast.character,
        &sheet.state,
        cast.source,
        cast.release,
    )
    .await?
    .into_iter()
    .find(|row| row.effect_id == selection.effect_id)
    .ok_or_else(|| Problem::conflict("Il lancio non è idoneo per questa riduzione."))?;
    let note = selection.equivalence_note.as_deref().map(str::trim);
    if remedy.attest_equivalent
        && note.is_none_or(|text| text.is_empty() || text.chars().count() > 240)
    {
        return Err(Problem::bad(
            "Registra il motivo per cui il lancio è un rimedio equivalente.",
        ));
    }
    if !remedy.attest_equivalent && note.is_some() {
        return Err(Problem::bad("La fonte indica già questo rimedio."));
    }
    let mut state = sheet.state.clone();
    rest_reduction::end_magic_reduction(&mut state, &remedy)?;
    let revision = save(tx, cast.campaign, cast.character, Some(&state), None).await?;
    let kind = "character.reduction_restored";
    let event = record_event(
        tx,
        cast.campaign,
        actor,
        GameEvent {
            kind,
            session_id: Some(cast.session),
            character_id: Some(cast.character),
            command_id: Some(cast.command),
            before: json!({"effectId":remedy.effect_id}),
            after: note.map_or(
                Value::Null,
                |text| json!({"_dmDetails":{"equivalenceNote":text}}),
            ),
            disclosure: None,
        },
    )
    .await?;
    append_history(
        tx, cast.campaign, cast.character, revision, actor.account_id, kind,
        json!({"endedEffectId":remedy.effect_id,"equivalenceAttested":note.is_some(),"gameEventId":event}),
    )
    .await?;
    changed_for_character(
        tx,
        cast.campaign,
        sheet.account_id,
        "character.sheet_changed",
    )
    .await?;
    Ok(revision)
}
