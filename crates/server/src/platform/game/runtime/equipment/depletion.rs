//! A depletion transition changes the definition carried by the same inventory row.

use grimoria_compendium::builder::EntryRef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{catalog_mechanics, charge_rule, initial_runtime};
use crate::platform::{
    Problem, Result,
    game::{Tx, inventory::Item},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Replacement {
    target: String,
}

#[derive(sqlx::FromRow)]
struct Target {
    release_id: Uuid,
    pack_id: String,
    version: String,
    entry_id: String,
    revision: i32,
    kind: String,
    data: Value,
    name: String,
    description: String,
    previous_names: Vec<String>,
    previous_descriptions: Vec<String>,
}

pub(super) async fn replace(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    item: &Item,
    replacement: Replacement,
) -> Result<Value> {
    let unavailable = || {
        Problem::conflict("La definizione prevista per l’esemplare trasformato non è disponibile.")
    };
    let origin: EntryRef =
        serde_json::from_value(item.definition["reference"].clone()).map_err(|_| unavailable())?;
    let original_release = item
        .definition
        .pointer("/mechanics/releaseId")
        .and_then(Value::as_str)
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or_else(unavailable)?;
    let target: Target = sqlx::query_as(
        "SELECT e.release_id,e.pack_id,e.version,e.entry_id,e.revision,e.kind,e.entry->'data' AS data,
                tr.summary->>'name' AS name,tr.description,
                ARRAY(SELECT s.name FROM grimoria.catalog_translations s
                      WHERE (s.release_id,s.entry_id)=(link.release_id,link.entry_id)) AS previous_names,
                ARRAY(SELECT s.description FROM grimoria.catalog_translations s
                      WHERE (s.release_id,s.entry_id)=(link.release_id,link.entry_id)) AS previous_descriptions
         FROM grimoria.catalog_relations link
         JOIN grimoria.catalog_entry_details e
           ON (e.release_id,e.entry_id)=(link.target_release_id,link.target_entry_id)
         JOIN grimoria.catalog_releases r ON r.id=e.release_id
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,'it') tr
         WHERE (link.release_id,link.entry_id,link.target_entry_id)=($1,$2,$3)
           AND link.kind='/charges/lastUse/replacement/target'
           AND e.kind IN ('weapon','magic-item')
           AND (r.campaign_id IS NULL OR r.campaign_id=$4)",
    ).bind(original_release).bind(&origin.entry_id).bind(&replacement.target).bind(campaign)
        .fetch_optional(&mut **tx).await?.ok_or_else(unavailable)?;
    let mut definition = item.definition.clone();
    if definition.get("depletionOrigin").is_none() {
        definition["depletionOrigin"] = json!(origin);
    }
    let reference = EntryRef {
        pack_id: target.pack_id,
        pack_version: target.version,
        entry_id: target.entry_id,
        revision: target.revision,
    };
    definition["mechanics"] = catalog_mechanics(
        tx,
        campaign,
        target.release_id,
        &reference.entry_id,
        &target.kind,
        target.data,
    )
    .await?;
    definition["reference"] = json!(reference);
    let secrets = item.refresh_catalog_labels(
        &target.previous_names,
        &target.previous_descriptions,
        &target.name,
        &target.description,
    )?;
    if definition["customName"] != true {
        definition["name"] = json!(target.name);
    }
    if definition["customDescription"] != true {
        definition["description"] = json!(target.description);
    }
    crate::platform::catalog::provenance::ensure_snapshot(tx, campaign, &definition["mechanics"])
        .await?;
    let mut runtime = initial_runtime(&definition)?;
    if !runtime["charges"].is_null() {
        // Changing form does not replenish the charge that triggered depletion.
        runtime["charges"]["current"] = json!(0);
        if charge_rule(&definition)["recharge"] == charge_rule(&item.definition)["recharge"]
            && let Some(previous) = item.runtime.get("lastChargeRecovery")
        {
            runtime["lastChargeRecovery"] = previous.clone();
        }
    }
    sqlx::query(
        "UPDATE grimoria.inventory_items SET definition=$3,runtime=$4,secrets=$5,revision=revision+1
                 WHERE campaign_id=$1 AND id=$2",
    )
    .bind(campaign)
    .bind(item.id)
    .bind(&definition)
    .bind(&runtime)
    .bind(&secrets)
    .execute(&mut **tx)
    .await?;
    Ok(runtime["charges"].clone())
}
