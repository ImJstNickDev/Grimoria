use std::collections::BTreeMap;

use grimoria_compendium::builder::EntryRef;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Field, Item, Mutation, Problem, Result, Tx, item, quantity, secret};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    #[serde(rename = "kind")]
    _kind: GrantKind,
    entry: Target,
    quantity: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum GrantKind {
    Entry,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    target: String,
}

#[derive(sqlx::FromRow)]
struct Link {
    path: String,
    release_id: Uuid,
    entry_id: String,
    pack_id: String,
    version: String,
    revision: i32,
}

fn unavailable() -> Problem {
    Problem::conflict("Il pacco non è apribile.")
}

fn component_count(units: i64, per_package: i64) -> Result<i64> {
    quantity(per_package)?;
    let count = units
        .checked_mul(per_package)
        .ok_or_else(quantity_conflict)?;
    quantity(count).map_err(|_| quantity_conflict())?;
    Ok(count)
}

fn quantity_conflict() -> Problem {
    Problem::conflict("La quantità dei contenuti supera il limite dell’inventario.")
}

pub(super) async fn open(
    tx: &mut Tx<'_>,
    mutation: &Mutation<'_>,
    package: &Item,
    character: Uuid,
    units: i64,
    preview: bool,
) -> Result<(Value, Value)> {
    let campaign = mutation.campaign;
    let actor = mutation.actor;
    quantity(units)?;
    if units > package.quantity {
        return Err(Problem::conflict("La quantità disponibile è cambiata."));
    }
    if !secret::definition_visible(tx, campaign, actor, package).await?
        || !secret::has_property_access(tx, campaign, actor, package, Field::Reference).await?
    {
        return Err(unavailable());
    }
    let reference: EntryRef = serde_json::from_value(package.definition["reference"].clone())
        .map_err(|_| unavailable())?;
    let release: Uuid =
        serde_json::from_value(package.definition["mechanics"]["releaseId"].clone())
            .map_err(|_| unavailable())?;
    let grants: Value = sqlx::query_scalar(
        "SELECT COALESCE(e.entry #> '{data,grants}', 'null'::jsonb) FROM grimoria.catalog_entry_details e
         JOIN grimoria.catalog_releases r ON r.id=e.release_id
         WHERE (e.release_id,e.entry_id,e.pack_id,e.version,e.revision)=($1,$2,$3,$4,$5)
           AND e.kind='equipment' AND NOT e.operational
           AND (r.campaign_id IS NULL OR r.campaign_id=$6)
           AND e.entry #> '{data,fixedPackage}'='true'::jsonb",
    )
    .bind(release)
    .bind(&reference.entry_id)
    .bind(&reference.pack_id)
    .bind(&reference.pack_version)
    .bind(i32::try_from(reference.revision).map_err(|_| unavailable())?)
    .bind(campaign)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(unavailable)?;
    let grants: Vec<Grant> = serde_json::from_value(grants).map_err(|_| unavailable())?;
    if !(1..=64).contains(&grants.len()) {
        return Err(unavailable());
    }
    let paths = (0..grants.len())
        .map(|index| format!("/grants/{index}/entry/target"))
        .collect::<Vec<_>>();
    let links: Vec<Link> = sqlx::query_as(
        "SELECT l.kind AS path,e.release_id,e.entry_id,e.pack_id,e.version,e.revision
         FROM grimoria.catalog_relations l
         JOIN grimoria.catalog_entry_details e ON (e.release_id,e.entry_id)=(l.target_release_id,l.target_entry_id)
         WHERE (l.release_id,l.entry_id)=($1,$2) AND l.kind=ANY($3)
           AND e.kind IN ('item','equipment','weapon','armor','shield','magic-item')",
    )
    .bind(release)
    .bind(&reference.entry_id)
    .bind(&paths)
    .fetch_all(&mut **tx)
    .await?;
    let linked: BTreeMap<_, _> = links
        .iter()
        .map(|link| (link.path.as_str(), link))
        .collect();
    if links.len() != paths.len() || linked.len() != paths.len() {
        return Err(unavailable());
    }
    let cyclic: bool = sqlx::query_scalar(
        "WITH RECURSIVE packages(release_id,entry_id) AS (
           SELECT $1::uuid,$2::text
           UNION
           SELECT l.target_release_id,l.target_entry_id
           FROM packages p
           JOIN grimoria.catalog_relations l USING(release_id,entry_id)
           JOIN grimoria.catalog_entries e ON (e.release_id,e.entry_id)=(l.target_release_id,l.target_entry_id)
           WHERE l.kind ~ '^/grants/[0-9]+/entry/target$'
             AND e.kind='equipment' AND e.entry #> '{data,fixedPackage}'='true'::jsonb
         )
         SELECT EXISTS (SELECT FROM packages p JOIN grimoria.catalog_relations l USING(release_id,entry_id)
           WHERE (l.target_release_id,l.target_entry_id)=($1,$2) AND l.kind ~ '^/grants/[0-9]+/entry/target$')",
    )
    .bind(release)
    .bind(&reference.entry_id)
    .fetch_one(&mut **tx)
    .await?;
    if cyclic {
        return Err(unavailable());
    }

    let mut components = Vec::with_capacity(grants.len());
    let mut batches = 0;
    for (path, grant) in paths.iter().zip(grants) {
        let link = linked
            .get(path.as_str())
            .filter(|link| link.entry_id == grant.entry.target)
            .ok_or_else(unavailable)?;
        let reference = EntryRef {
            entry_id: link.entry_id.clone(),
            pack_id: link.pack_id.clone(),
            pack_version: link.version.clone(),
            revision: u32::try_from(link.revision).map_err(|_| unavailable())?,
        };
        let count = component_count(units, grant.quantity.unwrap_or(1))?;
        let component = item::prepare_component(tx, campaign, actor, reference, link.release_id)
            .await
            .map_err(|error| {
                if error.status.is_server_error() {
                    error
                } else {
                    unavailable()
                }
            })?;
        batches += component.batches(count);
        if batches > 1_000 {
            return Err(quantity_conflict());
        }
        components.push((path, count, component));
    }

    item::authorize_transfer(actor, package)?;
    let remaining = package.quantity - units;
    item::set_quantity(tx, campaign, package, remaining).await?;
    let mut issued = Vec::with_capacity(components.len());
    for (path, count, mut prepared) in components {
        prepared.remember_package(package.id, release, &reference, path);
        let ids = item::insert(
            tx,
            campaign,
            item::Location::Character(character),
            count,
            &prepared,
        )
        .await?;
        // Item names are present only in the live quote, never in the durable event.
        issued.push(if preview {
            json!({"quantity":count,"name":prepared.public_name()})
        } else {
            json!({"quantity":count,"itemIds":ids})
        });
    }
    let before =
        json!({"itemId":package.id,"quantity":package.quantity,"itemRevision":package.revision});
    let after = json!({"itemId":package.id,"quantity":remaining,"itemRevision":package.revision + 1,
        "opened":units,"components":issued});
    Ok((before, after))
}
