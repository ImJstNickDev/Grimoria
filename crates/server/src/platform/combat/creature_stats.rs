//! Materialize private base statistics from the source bound to this instance.
use super::{model::Reference, *};
use crate::platform::builder::storage;
use grimoria_compendium::creature_stats::{
    ArmorClassFormula, ArmorClassInput, CastHitPointsFormula,
};

pub(super) fn cast_hit_points(block: &Value, cast_level: Option<u8>) -> Result<Option<i64>> {
    let (Some(level), Some(specification)) = (cast_level, block.get("castHitPointsFormula")) else {
        return Ok(None);
    };
    let formula: CastHitPointsFormula =
        serde_json::from_value(specification.clone()).map_err(|_| Problem::internal())?;
    Ok(formula.resolve(level))
}

pub(super) struct Source<'a> {
    pub campaign: Uuid,
    pub actor: &'a game::GameActor,
    pub reference: Option<&'a Reference>,
    pub creator: Option<Uuid>,
    pub cast_level: Option<u8>,
}

pub(super) async fn armor(
    tx: &mut Tx<'_>,
    source: Source<'_>,
    block: &Value,
) -> Result<Option<i64>> {
    let Some(specification) = block.get("armorClassFormula") else {
        return Ok(block["armorClass"].as_i64());
    };
    let formula: ArmorClassFormula =
        serde_json::from_value(specification.clone()).map_err(|_| Problem::internal())?;
    let input = match &formula.input {
        ArmorClassInput::CastLevel => source
            .cast_level
            .filter(|level| (1..=9).contains(level))
            .map(i64::from),
        ArmorClassInput::CreatorAbility { ability, feature } => {
            creator_stat(
                tx,
                &source,
                &feature.target,
                &format!("ability.{}.modifier", ability.key()),
                -5..=10,
            )
            .await?
        }
        ArmorClassInput::CreatorProficiency { feature } => {
            creator_stat(tx, &source, &feature.target, "proficiency.bonus", 2..=6).await?
        }
    };
    Ok(input.and_then(|input| formula.resolve(input)))
}

async fn creator_stat(
    tx: &mut Tx<'_>,
    source: &Source<'_>,
    feature: &str,
    stat: &str,
    range: std::ops::RangeInclusive<i64>,
) -> Result<Option<i64>> {
    let (Some(creator), Some(reference)) = (source.creator, source.reference) else {
        return Ok(None);
    };
    let grant: Option<(Uuid, i32)> = sqlx::query_as(
        "SELECT feature.release_id,feature.revision FROM grimoria.catalog_relations edge
         JOIN grimoria.campaign_catalog_entries feature ON feature.campaign_id=$1
           AND (feature.release_id,feature.entry_id)=(edge.target_release_id,edge.target_entry_id)
         WHERE (edge.release_id,edge.entry_id,edge.kind)=($2,$3,'/statBlock/armorClassFormula/input/feature/target')
           AND edge.target_entry_id=$4 AND feature.kind='feature'",
    ).bind(source.campaign).bind(reference.release_id).bind(&reference.entry_id).bind(feature)
        .fetch_optional(&mut **tx).await?;
    let Some((release, revision)) = grant else {
        return Ok(None);
    };
    let Some(sheet) =
        storage::combat_runtime(tx, source.campaign, source.actor, creator, false).await?
    else {
        return Ok(None);
    };
    let acquired = sheet.report.as_ref().is_some_and(|report| {
        sheet.references.iter().any(|pin| {
            pin.release_id == release
                && pin.entry_id == feature
                && pin.revision == revision
                && game::acquired_sheet_feature(pin, report).is_some()
        })
    });
    Ok(sheet
        .statistics
        .values
        .get(stat)
        .map(|stat| stat.value)
        .filter(|value| acquired && value.is_finite() && value.fract() == 0.0)
        .map(|value| value as i64)
        .filter(|value| range.contains(value)))
}
