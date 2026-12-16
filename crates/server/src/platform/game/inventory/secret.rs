use std::collections::BTreeSet;

use grimoria_compendium::builder::EntryRef;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    GameActor, Mutation, Problem, Result, Sheet, Tx,
    item::{Field, Item, Secret},
};

pub(super) fn find(item: &Item, property: Uuid) -> Result<Secret> {
    if item.quantity == 0 {
        return Err(Problem::missing());
    }
    item.secret_rows()?
        .into_iter()
        .find(|row| row.id == property)
        .ok_or_else(Problem::missing)
}

async fn grants(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: Uuid,
) -> Result<BTreeSet<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT g.property_id
         FROM grimoria.inventory_item_revelations g
         JOIN grimoria.characters c ON (c.campaign_id,c.id)=(g.campaign_id,g.character_id)
         WHERE g.campaign_id=$1 AND g.item_id=$2 AND c.account_id=$3
           AND c.status='active' AND g.joined_at=$4",
    )
    .bind(campaign)
    .bind(item)
    .bind(actor.account_id)
    .bind(actor.joined_at)
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect())
}

pub(in crate::platform) async fn has_property_access(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &Item,
    field: Field,
) -> Result<bool> {
    let catalog = catalog_access(tx, campaign, actor, item, reference(item)?.as_ref()).await?;
    let secret = item
        .secret_rows()?
        .into_iter()
        .find(|secret| secret.field == field);
    let revealed = if let Some(secret) = secret.as_ref().filter(|_| !actor.is_dm) {
        grants(tx, campaign, actor, item.id)
            .await?
            .contains(&secret.id)
    } else {
        false
    };
    Ok((actor.is_dm || secret.is_none() || revealed) && catalog.allows(item, field, revealed))
}

#[derive(sqlx::FromRow)]
struct CatalogAccess {
    operational: bool,
    visible: bool,
}

impl CatalogAccess {
    fn allows(&self, item: &Item, field: Field, revealed: bool) -> bool {
        !self.operational
            || self.visible
            || revealed
            || match field {
                Field::Name => item.definition["customName"] == true,
                Field::Description => item.definition["customDescription"] == true,
                Field::Text => true,
                Field::Reference | Field::Mechanics | Field::Charges => false,
            }
    }
}

async fn catalog_access(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &Item,
    reference: Option<&EntryRef>,
) -> Result<CatalogAccess> {
    let Some(reference) = reference else {
        return Ok(CatalogAccess {
            operational: false,
            visible: true,
        });
    };
    let acquired_on = item.character_id.filter(|character| {
        item.definition["seedOwner"]
            .as_str()
            .and_then(|value| Uuid::parse_str(value).ok())
            == Some(*character)
    });
    Ok(sqlx::query_as::<_, CatalogAccess>(
        "SELECT e.operational, CASE WHEN e.operational THEN
                 $7::uuid IS NOT NULL AND $9::uuid IS NOT NULL AND EXISTS (
                     SELECT FROM grimoria.catalog_sheet_grant_bindings($1,$2,$8,$9) pin
                     WHERE (pin.release_id,pin.entry_id)=(e.release_id,e.entry_id)
                       AND CASE WHEN $10::jsonb IS NULL THEN pin.recorded_path IS NULL
                                ELSE (pin.source_release_id,pin.source_entry_id,pin.grant_path)=
                                     (($10->>'sourceReleaseId')::uuid,$10->>'sourceEntryId',$10->>'path') END)
             ELSE $8 OR (grimoria.catalog_entry_visible($1,$2,false,e.release_id,e.entry_id,e.visibility)
                   AND NOT EXISTS (SELECT FROM grimoria.campaign_catalog_entries p
                       WHERE p.campaign_id=$1 AND p.entry_id=e.entry_id
                         AND NOT grimoria.catalog_entry_visible($1,$2,false,p.release_id,p.entry_id,p.visibility)))
             END AS visible
            FROM grimoria.catalog_entry_details e
            JOIN grimoria.catalog_releases r ON r.id=e.release_id
            WHERE (r.campaign_id IS NULL OR r.campaign_id=$1)
              AND (e.pack_id,e.version,e.entry_id,e.revision)=($3,$4,$5,$6)
              AND ($7::uuid IS NULL OR e.release_id=$7)
            ORDER BY e.operational DESC,visible DESC,r.campaign_id NULLS LAST LIMIT 1",
    )
    .bind(campaign).bind(actor.account_id).bind(&reference.pack_id).bind(&reference.pack_version)
    .bind(&reference.entry_id).bind(i32::try_from(reference.revision).map_err(|_| Problem::internal())?)
    .bind(release_id(item)).bind(actor.is_dm).bind(acquired_on)
    .bind(item.definition.get("grantCustody")).fetch_optional(&mut **tx).await?
    .unwrap_or(CatalogAccess { operational: false, visible: actor.is_dm }))
}

fn release_id(item: &Item) -> Option<Uuid> {
    item.definition
        .pointer("/mechanics/releaseId")
        .and_then(Value::as_str)
        .and_then(|id| Uuid::parse_str(id).ok())
}

fn reference(item: &Item) -> Result<Option<EntryRef>> {
    let Some(reference) = item
        .definition
        .get("reference")
        .filter(|value| !value.is_null())
    else {
        return Ok(None);
    };
    Ok(Some(
        serde_json::from_value(reference.clone()).map_err(|_| Problem::internal())?,
    ))
}

pub(in crate::platform) async fn definition_visible(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &Item,
) -> Result<bool> {
    let catalog = catalog_access(tx, campaign, actor, item, reference(item)?.as_ref()).await?;
    if actor.is_dm && !catalog.operational {
        return Ok(true);
    }
    let secrets = item.secret_rows()?;
    let shared = if secrets.is_empty() || actor.is_dm {
        BTreeSet::new()
    } else {
        grants(tx, campaign, actor, item.id).await?
    };
    if !actor.is_dm
        && secrets
            .iter()
            .any(|secret| secret.field == Field::Name && !shared.contains(&secret.id))
    {
        return Ok(false);
    }
    if let Some(secret) = secrets
        .iter()
        .find(|secret| secret.field == Field::Mechanics)
    {
        return Ok(shared.contains(&secret.id) || actor.is_dm && catalog.visible);
    }
    Ok(catalog.visible
        || !catalog.operational && item.definition["publishedFromPossession"] == true)
}

pub(in crate::platform) async fn view_item(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &Item,
) -> Result<Value> {
    let secrets = item.secret_rows()?;
    let allowed = if actor.is_dm || secrets.is_empty() {
        BTreeSet::new()
    } else {
        grants(tx, campaign, actor, item.id).await?
    };
    let reference = reference(item)?;
    let catalog = catalog_access(tx, campaign, actor, item, reference.as_ref()).await?;
    let custom = |name| item.definition.get(name).and_then(Value::as_bool) == Some(true);
    let can_read = |secret: &Secret| {
        let revealed = allowed.contains(&secret.id);
        (actor.is_dm || revealed) && catalog.allows(item, secret.field, revealed)
    };
    let known = |field| {
        secrets
            .iter()
            .find(|secret| secret.field == field && can_read(secret))
    };
    let name = known(Field::Name)
        .and_then(|secret| secret.value.as_deref())
        .unwrap_or_else(|| {
            if catalog.visible || custom("customName") {
                item.public_name()
            } else {
                "Oggetto non identificato"
            }
        });
    let name_hidden =
        secrets.iter().any(|secret| secret.field == Field::Name) && known(Field::Name).is_none();
    let description = known(Field::Description)
        .and_then(|secret| secret.value.as_deref())
        .unwrap_or_else(|| {
            if (catalog.visible && !name_hidden) || custom("customDescription") {
                item.definition["description"].as_str().unwrap_or_default()
            } else {
                ""
            }
        });
    let mut properties = Vec::new();
    for secret in secrets.iter().filter(|secret| can_read(secret)) {
        let value = secret.value.as_deref().map_or_else(
            || match secret.field {
                Field::Charges => item
                    .runtime
                    .pointer("/charges/current")
                    .and_then(Value::as_u64)
                    .zip(
                        item.runtime
                            .pointer("/charges/maximum")
                            .and_then(Value::as_u64),
                    )
                    .map_or(Value::Null, |(current, maximum)| {
                        json!(format!("{current} / {maximum}"))
                    }),
                _ => Value::Null,
            },
            |text| json!(text),
        );
        let mut property = json!({"label":secret.label,"value":value});
        if actor.is_dm {
            let targets: Vec<Uuid> = sqlx::query_scalar(
                "SELECT grimoria.character_reveal_target(c.reveal_target_id,m.joined_at)
                 FROM grimoria.inventory_item_revelations r
                 JOIN grimoria.characters c ON (c.campaign_id,c.id)=(r.campaign_id,r.character_id)
                 JOIN grimoria.memberships m ON (m.campaign_id,m.account_id)=(c.campaign_id,c.account_id)
                 JOIN grimoria.accounts a ON a.id=m.account_id AND NOT a.suspended
                 WHERE r.campaign_id=$1 AND r.item_id=$2 AND r.property_id=$3 AND c.status='active'
                   AND m.role='player' AND m.revoked_at IS NULL AND m.joined_at=r.joined_at
                 ORDER BY 1",
            )
            .bind(campaign).bind(item.id).bind(secret.id).fetch_all(&mut **tx).await?;
            property["id"] = json!(secret.id);
            property["field"] = json!(secret.field);
            property["revealedTo"] = json!(targets);
        }
        properties.push(property);
    }
    let mut view = json!({
        "id": item.id, "revision": item.revision, "quantity":item.quantity,
        "name": name, "description": description, "properties": properties,
    });
    if actor.is_dm {
        view["apparentName"] = json!(if catalog.visible || custom("customName") {
            item.public_name()
        } else {
            "Oggetto non identificato"
        });
        let catalog_description_hidden = secrets.iter().any(|secret| secret.field == Field::Name)
            && !custom("customDescription");
        view["apparentDescription"] =
            if catalog_description_hidden || !catalog.visible && !custom("customDescription") {
                json!("")
            } else {
                json!(item.definition["description"].as_str().unwrap_or_default())
            };
    }
    let reference_gate = secrets.iter().any(|secret| {
        matches!(
            secret.field,
            Field::Reference | Field::Description | Field::Mechanics | Field::Charges
        ) && !allowed.contains(&secret.id)
    });
    if let Some(reference) = reference
        && !name_hidden
        && (actor.is_dm && catalog.visible
            || known(Field::Reference).is_some()
            || (!reference_gate && catalog.visible))
    {
        view["reference"] = json!(reference);
        if item.character_id.is_some()
            && (actor.is_dm
                || catalog.visible
                    && secrets
                        .iter()
                        .filter(|secret| {
                            matches!(secret.field, Field::Mechanics | Field::Reference)
                        })
                        .all(can_read))
            && item.definition.pointer("/mechanics/data/fixedPackage") == Some(&Value::Bool(true))
            && release_id(item).is_some()
        {
            view["fixedPackage"] = json!(true);
        }
    }
    Ok(view)
}

pub(super) async fn target_projection(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    item: &Item,
) -> Result<Value> {
    let visible = view_item(tx, campaign, actor, item).await?;
    let name = visible["apparentName"]
        .as_str()
        .or(visible["name"].as_str())
        .unwrap_or("Oggetto");
    Ok(json!({"kind":"object","id":item.id,"revision":item.revision,"name":name}))
}

pub(super) async fn identified(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    sheet: &Sheet,
) -> Result<Vec<Value>> {
    if actor.is_dm || !sheet.eligible {
        return Ok(Vec::new());
    }
    let items: Vec<Item> = sqlx::query_as(
        "SELECT DISTINCT i.id,i.character_id,i.deposit_id,i.quantity,i.revision,i.definition,i.runtime,i.secrets,i.acquired_at
         FROM grimoria.inventory_item_revelations g
         JOIN grimoria.inventory_items i ON (i.campaign_id,i.id)=(g.campaign_id,g.item_id)
         WHERE g.campaign_id=$1 AND g.character_id=$2 AND g.joined_at=$3
           AND i.character_id IS DISTINCT FROM $2 AND i.quantity>0
         ORDER BY i.acquired_at,i.id",
    )
    .bind(campaign).bind(sheet.id).bind(actor.joined_at).fetch_all(&mut **tx).await?;
    let mut views = Vec::new();
    for item in items {
        let view = view_item(tx, campaign, actor, &item).await?;
        let mut projected =
            json!({"id":item.id,"name":view["name"],"properties":view["properties"]});
        let reference_revealed = item
            .secret_rows()?
            .iter()
            .any(|secret| secret.field == Field::Reference)
            && has_property_access(tx, campaign, actor, &item, Field::Reference).await?;
        if reference_revealed && let Some(reference) = view.get("reference") {
            projected["reference"] = reference.clone();
        }
        views.push(projected);
    }
    Ok(views)
}

pub(super) async fn change(
    tx: &mut Tx<'_>,
    mutation: &mut Mutation<'_>,
    item: &Item,
    property: &Secret,
    recipient: &mut Sheet,
    reveal: bool,
) -> Result<()> {
    let campaign = mutation.campaign;
    let changed = if reveal {
        sqlx::query(
            "INSERT INTO grimoria.inventory_item_revelations (campaign_id,item_id,property_id,character_id,joined_at)
             VALUES ($1,$2,$3,$4,$5)
             ON CONFLICT (item_id,property_id,character_id) DO UPDATE SET joined_at=EXCLUDED.joined_at
             WHERE grimoria.inventory_item_revelations.joined_at IS DISTINCT FROM EXCLUDED.joined_at",
        )
        .bind(campaign).bind(item.id).bind(property.id).bind(recipient.id).bind(recipient.joined_at)
        .execute(&mut **tx).await?.rows_affected() != 0
    } else {
        sqlx::query(
            "DELETE FROM grimoria.inventory_item_revelations
             WHERE campaign_id=$1 AND item_id=$2 AND property_id=$3 AND character_id=$4 AND joined_at=$5",
        )
        .bind(campaign).bind(item.id).bind(property.id).bind(recipient.id).bind(recipient.joined_at)
        .execute(&mut **tx).await?.rows_affected() != 0
    };
    if changed {
        // The authorized projection resolves the grant at read time. History
        // never retains a property identifier, text, count or definition.
        mutation
            .change(
                tx,
                recipient,
                "inventory.identification_changed",
                json!({}),
                json!({"revealed":reveal}),
            )
            .await?;
        mutation.private_event(tx, "inventory.identification_recorded", json!({
            "itemId": item.id, "propertyId": property.id, "recipientId":recipient.id, "revealed":reveal,
        })).await?;
    }
    Ok(())
}
