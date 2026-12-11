use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::{
    LockedSheet, Result, Tx,
    resources::{Conversion, ConversionId, Pool, acquired, entry_reference},
};
use crate::platform::builder::storage::SheetReference;

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Trigger {
    SpendSpellSlot,
    BonusAction,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Rearm {
    ShortOrLong,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    target: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Definition {
    version: u8,
    resource: Target,
    trigger: Trigger,
    rearm: Option<Rearm>,
}

#[derive(sqlx::FromRow)]
struct LinkedDeclaration {
    release_id: Uuid,
    entry_id: String,
    target_release_id: Uuid,
    target_entry_id: String,
    declaration: Value,
}

pub(super) struct Recovery<'a> {
    source: &'a SheetReference,
    resource: &'a Pool,
    trigger: Trigger,
}

pub(super) async fn qualified<'a>(
    tx: &mut Tx<'_>,
    sheet: &LockedSheet,
    references: &'a [SheetReference],
    pools: &'a [Pool],
) -> Result<Vec<Recovery<'a>>> {
    let pins: Vec<_> = references
        .iter()
        .filter(|pin| pin.kind == "feature" && acquired(pin, &sheet.report).is_some())
        .collect();
    if pins.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<LinkedDeclaration> = sqlx::query_as(
        "SELECT e.release_id, e.entry_id, link.target_release_id, link.target_entry_id,
                e.entry#>'{data,resourceRecovery}' AS declaration
         FROM unnest($1::uuid[], $2::text[]) AS p(release_id,entry_id)
         JOIN grimoria.catalog_entries e USING(release_id,entry_id)
         JOIN grimoria.catalog_relations link USING(release_id,entry_id)
         WHERE link.kind='/resourceRecovery/resource/target'
         ORDER BY e.entry_id, e.release_id",
    )
    .bind(pins.iter().map(|pin| pin.release_id).collect::<Vec<_>>())
    .bind(pins.iter().map(|pin| &pin.entry_id).collect::<Vec<_>>())
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let definition: Definition = serde_json::from_value(row.declaration).ok()?;
            if definition.version != 1
                || definition.resource.target != row.target_entry_id
                || (definition.trigger == Trigger::BonusAction) != definition.rearm.is_some()
            {
                return None;
            }
            let source = pins
                .iter()
                .copied()
                .find(|pin| pin.release_id == row.release_id && pin.entry_id == row.entry_id)?;
            let target = references.iter().find(|pin| {
                pin.release_id == row.target_release_id
                    && pin.entry_id == row.target_entry_id
                    && matches!(pin.kind.as_str(), "resource" | "feature")
            })?;
            let resource = pools
                .iter()
                .find(|pool| pool.kind == "custom" && pool.derives_from(target))?;
            Some(Recovery {
                source,
                resource,
                trigger: definition.trigger,
            })
        })
        .collect())
}

pub(super) fn slot_conversions(recoveries: &[Recovery<'_>], pools: &[Pool]) -> Vec<Conversion> {
    recoveries
        .iter()
        .filter(|row| row.trigger == Trigger::SpendSpellSlot && row.resource.recoverable() > 0)
        .flat_map(|row| {
            pools
                .iter()
                .filter(|pool| pool.slot() && pool.current > 0)
                .map(|pool| Conversion {
                    id: ConversionId::SlotToResource,
                    source: entry_reference(row.source),
                    from_resource_id: pool.id,
                    to_resource_id: row.resource.id,
                })
        })
        .collect()
}
