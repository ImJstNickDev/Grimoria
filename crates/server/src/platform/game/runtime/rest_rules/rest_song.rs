use super::{Choice, LockedSheet, Outcome, feature_data::acquired_feature_data, hit_points};
use crate::platform::{
    Problem, Result,
    builder::storage::SheetReference,
    game::{Tx, effects},
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Definition {
    version: u8,
    die_faces: u8,
}

pub(in crate::platform::game::runtime) async fn performer_die(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    references: &[SheetReference],
) -> Result<Option<u8>> {
    if hit_points(&sheet.state)?.current == 0 || effects::activation_incapacitated(&sheet.state)? {
        return Ok(None);
    }
    Ok(
        acquired_feature_data(tx, &sheet.report, references, "restSong")
            .await?
            .into_iter()
            .filter_map(|(_, data)| serde_json::from_value::<Definition>(data).ok())
            .filter(|declaration| declaration.version == 1 && valid_die(declaration.die_faces))
            .map(|declaration| declaration.die_faces)
            .max(),
    )
}

fn valid_die(faces: u8) -> bool {
    matches!(faces, 6 | 8 | 10 | 12)
}

pub(in crate::platform::game::runtime) fn attach(outcome: &mut Outcome, faces: u8) -> Result<()> {
    let Some(Choice::SpendHitDice { song_faces, .. }) = outcome
        .pending
        .iter_mut()
        .find(|choice| matches!(choice, Choice::SpendHitDice { .. }))
    else {
        return Err(Problem::conflict(
            "Il beneficiario del canto non può recuperare punti ferita spendendo Dadi Vita.",
        ));
    };
    *song_faces = Some(faces);
    Ok(())
}

pub(in crate::platform::game::runtime) fn can_heal(sheet: &LockedSheet) -> Result<bool> {
    let points = hit_points(&sheet.state)?;
    Ok(points.current < points.maximum && !effects::prevents_healing(sheet.state.get("effects"))?)
}

pub(super) fn heal(sheet: &mut LockedSheet, faces: u8, result: u8) -> Result<()> {
    if !valid_die(faces) || !(1..=faces).contains(&result) {
        return Err(Problem::bad(
            "Il risultato fisico non rientra nelle facce del dado del canto.",
        ));
    }
    if !can_heal(sheet)? {
        return Err(Problem::conflict(
            "Il beneficio del canto non è più applicabile ai punti ferita.",
        ));
    }
    let points = hit_points(&sheet.state)?;
    sheet.state["hitPoints"]["current"] = json!(
        points
            .current
            .saturating_add(u32::from(result))
            .min(points.maximum)
    );
    Ok(())
}
