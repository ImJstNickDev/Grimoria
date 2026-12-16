use std::collections::{BTreeMap, BTreeSet};

use grimoria_compendium::builder::EntryRef;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{Problem, Result, Tx, requires_instance, seed_runtime};
use crate::platform::game::runtime::resources::{read_reference, rows};

pub(in crate::platform::game) async fn catalog_mechanics(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    release_id: Uuid,
    entry_id: &str,
    kind: &str,
    data: Value,
) -> Result<Value> {
    let profiled = data.get("weaponProfile").is_some();
    let base: Option<(String, Value, Uuid, String)> = if let Some(target) =
        data.pointer("/base/target").and_then(Value::as_str)
    {
        sqlx::query_as(
            "SELECT e.kind, COALESCE(e.entry->'data', '{}'::jsonb),e.release_id,e.entry_id FROM grimoria.catalog_relations l
             JOIN grimoria.catalog_entry_details e ON (e.release_id,e.entry_id)=(l.target_release_id,l.target_entry_id)
             JOIN grimoria.catalog_releases r ON r.id=e.release_id
             WHERE (l.release_id,l.entry_id)=($1,$2) AND l.target_entry_id=$3
               AND (r.campaign_id IS NULL OR r.campaign_id=$4)
               AND (NOT $5 OR l.kind='/base/target')
             LIMIT 1",
        )
        .bind(release_id).bind(entry_id).bind(target).bind(campaign).bind(profiled)
        .fetch_optional(&mut **tx).await?
    } else {
        None
    };
    let mut mechanics = json!({"releaseId":release_id,"kind":kind,"data":data});
    if let Some((kind, data, release, entry)) = base {
        mechanics["baseKind"] = json!(kind);
        mechanics["baseData"] = data;
        mechanics["baseReleaseId"] = json!(release);
        mechanics["baseEntryId"] = json!(entry);
    }
    if profiled {
        mechanics["weaponData"] = weapon_profile(&mechanics)?;
    }
    Ok(mechanics)
}

fn weapon_profile(mechanics: &Value) -> Result<Value> {
    let data = &mechanics["data"];
    let profile = &data["weaponProfile"];
    let mut resolved = if data.get("base").is_some() {
        if mechanics["baseKind"] != "weapon" {
            return Err(Problem::conflict(
                "L’arma base del profilo non è disponibile.",
            ));
        }
        mechanics["baseData"].clone()
    } else {
        let mut tags: Vec<&str> = rows(&data["tags"])
            .filter_map(Value::as_str)
            .filter(|tag| !matches!(*tag, "m" | "melee" | "r" | "ranged"))
            .collect();
        let mode = profile["mode"].as_str().ok_or_else(Problem::internal)?;
        tags.push(mode);
        json!({"tags":tags,"category":profile["category"]})
    };
    for field in [
        "damage",
        "alternateDamage",
        "properties",
        "gripRequirement",
        "rangeFeet",
        "longRangeFeet",
    ] {
        if let Some(value) = profile.get(field) {
            resolved[field] = value.clone();
        }
    }
    Ok(resolved)
}

#[derive(sqlx::FromRow)]
struct Source {
    release_id: Uuid,
    kind: String,
    data: Value,
    name: String,
    id: String,
    pack: String,
    version: String,
    revision: i32,
}

pub(super) async fn legacy_definitions(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    state: &Value,
) -> Result<BTreeMap<EntryRef, (String, Value)>> {
    let references: Vec<_> = rows(&state["items"])
        .filter_map(|row| read_reference(&row["reference"]))
        .collect();
    if references.is_empty() {
        return Ok(BTreeMap::new());
    }
    let sources: Vec<Source> = sqlx::query_as(
        "WITH wanted AS (
            SELECT * FROM jsonb_to_recordset($3::jsonb) AS q(
                \"packId\" text, \"packVersion\" text, \"entryId\" text, revision integer))
         SELECT DISTINCT ON (e.pack_id,e.version,e.entry_id,e.revision)
             e.release_id,e.kind,COALESCE(e.entry->'data','{}'::jsonb) AS data,
             t.summary->>'name' AS name,e.entry_id AS id,e.pack_id AS pack,e.version,e.revision
         FROM grimoria.catalog_entry_details e
         JOIN wanted w ON (e.pack_id,e.version,e.entry_id,e.revision)=(w.\"packId\",w.\"packVersion\",w.\"entryId\",w.revision)
         JOIN grimoria.catalog_releases r ON r.id=e.release_id
         CROSS JOIN LATERAL grimoria.catalog_localized_entry(e.release_id,e.entry_id,'it') t
         WHERE (r.campaign_id IS NULL OR r.campaign_id=$1) AND EXISTS (
             SELECT FROM grimoria.catalog_references p
             WHERE (p.campaign_id,p.character_id,p.release_id,p.entry_id,p.revision)=($1,$2,e.release_id,e.entry_id,e.revision))
         ORDER BY e.pack_id,e.version,e.entry_id,e.revision,r.campaign_id NULLS LAST",
    ).bind(campaign).bind(character).bind(json!(references)).fetch_all(&mut **tx).await?;
    let mut out = BTreeMap::new();
    for src in sources {
        let mechanics =
            catalog_mechanics(tx, campaign, src.release_id, &src.id, &src.kind, src.data).await?;
        let reference = EntryRef {
            pack_id: src.pack,
            pack_version: src.version,
            entry_id: src.id,
            revision: src.revision,
        };
        out.insert(reference, (src.name, mechanics));
    }
    Ok(out)
}

pub(super) fn legacy_id(character: Uuid, index: usize, row: &Value) -> Uuid {
    if let Some(id) = row["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()) {
        return id;
    }
    let mut hash = Sha256::new();
    hash.update(b"grimoria.inventory-seed.v1\0");
    hash.update(character.as_bytes());
    hash.update(index.to_be_bytes());
    let mut id = [0; 16];
    id.copy_from_slice(&hash.finalize()[..16]);
    Uuid::from_bytes(id)
}

pub(super) async fn seeded_ids(tx: &mut Tx<'_>, character: Uuid) -> Result<BTreeSet<Uuid>> {
    let ids: Vec<_> = sqlx::query_scalar(
        "SELECT legacy_id FROM grimoria.inventory_seeded_items WHERE character_id=$1",
    )
    .bind(character)
    .fetch_all(&mut **tx)
    .await?;
    Ok(ids.into_iter().collect())
}

// The caller holds the sheet write lock, or is creating a new sheet.
pub(in crate::platform) async fn seed(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    state: &Value,
    build: &Value,
) -> Result<()> {
    let known = seeded_ids(tx, character).await?;
    let pending: Vec<_> = rows(&state["items"])
        .enumerate()
        .map(|(index, row)| (legacy_id(character, index, row), row))
        .filter(|(id, row)| !known.contains(id) && row["quantity"].as_u64().unwrap_or(1) > 0)
        .collect();
    if pending.is_empty() {
        return Ok(());
    }
    let origin_mode: String = sqlx::query_scalar(
        "SELECT mode FROM grimoria.character_sheets WHERE campaign_id=$1 AND character_id=$2",
    )
    .bind(campaign)
    .bind(character)
    .fetch_one(&mut **tx)
    .await?;
    let sources = legacy_definitions(tx, campaign, character, state).await?;
    let seeded_equipment: BTreeSet<_> = rows(&state["items"])
        .enumerate()
        .filter(|(index, row)| known.contains(&legacy_id(character, *index, row)))
        .filter_map(|(_, row)| read_reference(&row["reference"]))
        .collect();
    let mut equipped: BTreeSet<_> = rows(&build["equipped"])
        .filter_map(read_reference)
        .filter(|r| !seeded_equipment.contains(r))
        .collect();
    for (id, row) in pending {
        let reference = read_reference(&row["reference"]);
        let source = reference.as_ref().and_then(|r| sources.get(r));
        let active = reference.as_ref().is_some_and(|r| equipped.remove(r));
        let mut definition = json!({
            "name":row["name"].as_str().filter(|name| !name.trim().is_empty()).or_else(|| source.map(|(name,_)| name.as_str())).unwrap_or("Oggetto trascritto"),
            "description":row["description"].as_str().unwrap_or_default(),
            "seedOwner":character,"seedSource":id,"seedMode":origin_mode,
        });
        if let Some(reference) = reference {
            definition["reference"] = json!(reference);
        }
        if let Some((_, mechanics)) = source {
            definition["mechanics"] = mechanics.clone();
        }
        if let Some(custody) = row.get("grantCustody") {
            definition["grantCustody"] = custody.clone();
        }
        let mut runtime = seed_runtime(&definition, state, Some(id), active)?;
        let quantity = i64::try_from(row["quantity"].as_u64().unwrap_or(1))
            .map_err(|_| Problem::internal())?;
        let split = requires_instance(&definition, &runtime);
        let rest = if split && quantity > 1 {
            let mut rest = seed_runtime(&definition, state, None, false)?;
            if rest["charges"].is_null()
                && let Some(maximum) = runtime["charges"]["maximum"].as_u64()
            {
                rest["charges"] = json!({"current":null,"maximum":maximum});
            }
            if !rest["charges"].is_null() {
                require_charge_reconciliation(&mut rest);
                if !rows(&state["resources"]).any(|r| r["itemChargeFor"] == id.to_string()) {
                    require_charge_reconciliation(&mut runtime);
                }
            }
            Some(rest)
        } else {
            None
        };
        let recorded=sqlx::query("INSERT INTO grimoria.inventory_seeded_items (character_id,legacy_id) VALUES ($1,$2) ON CONFLICT DO NOTHING")
            .bind(character).bind(id).execute(&mut **tx).await?;
        if recorded.rows_affected() == 0 {
            continue;
        }
        let preferred:Option<Uuid>=sqlx::query_scalar(
            "INSERT INTO grimoria.inventory_items (id,campaign_id,character_id,quantity,definition,runtime)
             VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (id) DO NOTHING RETURNING id",
        ).bind(id).bind(campaign).bind(character).bind(if split {1} else {quantity}).bind(&definition).bind(&runtime)
        .fetch_optional(&mut **tx).await?;
        let canonical = if let Some(id) = preferred {
            id
        } else {
            sqlx::query_scalar("INSERT INTO grimoria.inventory_items (id,campaign_id,character_id,quantity,definition,runtime)
                VALUES (gen_random_uuid(),$1,$2,$3,$4,$5) RETURNING id")
                .bind(campaign).bind(character).bind(if split {1} else {quantity}).bind(&definition).bind(&runtime)
                .fetch_one(&mut **tx).await?
        };
        if let Some(runtime) = rest {
            sqlx::query("INSERT INTO grimoria.inventory_items (id,campaign_id,character_id,quantity,definition,runtime)
                 SELECT gen_random_uuid(),$1,$2,1,$3,$4 FROM generate_series(2::bigint,$5)")
                .bind(campaign).bind(character).bind(&definition).bind(runtime).bind(quantity).execute(&mut **tx).await?;
        }
        if super::mechanics::kind(&definition) == Some("weapon")
            && let Some(reference) = read_reference(&definition["reference"])
        {
            migrate_favorite(tx, character, &reference, canonical).await?;
        }
    }
    Ok(())
}

fn require_charge_reconciliation(runtime: &mut Value) {
    runtime["charges"]["current"] = Value::Null;
    runtime["chargeReconciliationRequired"] = json!(true);
}

pub(in crate::platform) async fn migrate_seeded(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    character: Uuid,
    state: &Value,
) -> Result<()> {
    let seeded = seeded_ids(tx, character).await?;
    if seeded.is_empty() {
        return Ok(());
    }
    let rows_by_id: BTreeMap<_, _> = rows(&state["items"])
        .enumerate()
        .map(|(index, row)| (legacy_id(character, index, row), row))
        .collect();
    let sources = legacy_definitions(tx, campaign, character, state).await?;
    for item in crate::platform::game::inventory::items(tx, campaign, character).await? {
        if item.definition.get("depletionOrigin").is_some() {
            continue;
        }
        let owner = item.definition["seedOwner"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok());
        if owner.is_some_and(|owner| owner != character) {
            continue;
        }
        let seed = item.definition["seedSource"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .unwrap_or(item.id);
        if !seeded.contains(&seed) {
            continue;
        }
        let Some(row) = rows_by_id.get(&seed) else {
            continue;
        };
        let Some(reference) = read_reference(&row["reference"]) else {
            continue;
        };
        if read_reference(&item.definition["reference"]).as_ref() == Some(&reference) {
            continue;
        }
        let Some((localized, mechanics)) = sources.get(&reference) else {
            continue;
        };
        let mut definition = item.definition;
        definition["reference"] = json!(reference);
        definition["mechanics"] = mechanics.clone();
        if definition["customName"] != true {
            definition["name"] = json!(
                row["name"]
                    .as_str()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or(localized)
            );
        }
        let mut runtime = item.runtime;
        if runtime["charges"].is_null() {
            let derived = super::initial_runtime(&definition)?;
            if !derived["charges"].is_null() {
                runtime["charges"] = derived["charges"].clone();
                require_charge_reconciliation(&mut runtime);
            }
        }
        sqlx::query(
            "UPDATE grimoria.inventory_items SET definition=$4,runtime=$5,revision=revision+1
                     WHERE campaign_id=$1 AND character_id=$2 AND id=$3",
        )
        .bind(campaign)
        .bind(character)
        .bind(item.id)
        .bind(definition)
        .bind(runtime)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

// v0.5.6 selected a weapon reference even if it had not been equipped. A unique
// instance now owns the saved preference; it reappears when equipped again.
async fn migrate_favorite(
    tx: &mut Tx<'_>,
    character: Uuid,
    reference: &EntryRef,
    instance: Uuid,
) -> Result<()> {
    sqlx::query("UPDATE grimoria.character_runtime_state
         SET state=jsonb_set(state,'{favorites}',
            (SELECT jsonb_agg(CASE WHEN favorite=$2 THEN $3 ELSE favorite END)
             FROM jsonb_array_elements_text(state->'favorites') favorite))
         WHERE character_id=$1 AND jsonb_typeof(state->'favorites')='array' AND state->'favorites' ? $2")
        .bind(character).bind(format!("weapon:{}",reference.key())).bind(format!("weapon:{instance}"))
        .execute(&mut **tx).await?;
    Ok(())
}
