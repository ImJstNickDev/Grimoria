use crate::platform::{
    Result,
    builder::storage::SheetReference,
    game::{Tx, runtime::resources::acquired},
};
use serde_json::Value;
use uuid::Uuid;

pub(in crate::platform::game::runtime) async fn acquired_feature_data<'a>(
    tx: &mut Tx<'_>,
    report: &Value,
    references: &'a [SheetReference],
    field: &str,
) -> Result<Vec<(&'a SheetReference, Value)>> {
    let pins: Vec<_> = references
        .iter()
        .filter(|pin| pin.kind == "feature" && acquired(pin, report).is_some())
        .collect();
    if pins.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(Uuid, String, Value)> = sqlx::query_as(
        "SELECT e.release_id, e.entry_id, e.entry #> ARRAY['data',$3]
         FROM unnest($1::uuid[], $2::text[]) AS p(release_id,entry_id)
         JOIN grimoria.catalog_entries e USING(release_id,entry_id)
         WHERE e.kind = 'feature' AND e.entry #> ARRAY['data',$3] IS NOT NULL
         ORDER BY e.entry_id, e.release_id",
    )
    .bind(pins.iter().map(|pin| pin.release_id).collect::<Vec<_>>())
    .bind(pins.iter().map(|pin| &pin.entry_id).collect::<Vec<_>>())
    .bind(field)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(release_id, entry_id, value)| {
            let pin = pins
                .iter()
                .find(|pin| pin.release_id == release_id && pin.entry_id == entry_id)?;
            Some((*pin, value))
        })
        .collect())
}
