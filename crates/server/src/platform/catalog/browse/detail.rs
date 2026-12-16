use std::collections::{BTreeMap, HashSet};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};
use grimoria_compendium::{
    Entry, domain_schema::creature_token, physical_lookup::PhysicalLookup,
    semantic::requires_concrete_variant,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use super::{context, language};
use crate::platform::{Problem, Result, equipment_errata::EquipmentRule};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DetailQuery {
    lang: Option<String>,
    release_id: Option<Uuid>,
    revision: Option<i32>,
    pack_id: Option<String>,
    pack_version: Option<String>,
    include_links: Option<bool>,
    projection: Option<Projection>,
    physical_total: Option<i32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Projection {
    Detail,
    Vtt,
}

#[derive(FromRow)]
struct Detail {
    release_id: Uuid,
    summary: Value,
    description: String,
    price: Option<Value>,
    entry: sqlx::types::Json<Entry>,
    allowed_targets: Vec<String>,
    readable_table_targets: Vec<String>,
    relations: Value,
    links: Value,
    variants: Value,
}

fn hidden_reference(value: &Value, allowed: &HashSet<String>) -> bool {
    value
        .get("target")
        .and_then(Value::as_str)
        .is_some_and(|id| !allowed.contains(id))
}

fn contains_hidden_reference(value: &Value, allowed: &HashSet<String>) -> bool {
    match value {
        Value::Array(values) => values.iter().any(|v| contains_hidden_reference(v, allowed)),
        Value::Object(object) => {
            hidden_reference(value, allowed)
                || object.iter().any(|(key, value)| {
                    // A linked set stays readable if only some candidates are visible.
                    !(key == "options"
                        && object.get("kind").is_some_and(|kind| kind == "gamingSet"))
                        && contains_hidden_reference(value, allowed)
                })
        }
        _ => false,
    }
}

fn project_fields(fields: &mut Map<String, Value>, allowed: &HashSet<String>) {
    fields.retain(|field, value| {
        if matches!(
            field.as_str(),
            "rows" | "options" | "prerequisites" | "modifiers" | "grants"
        ) && let Some(items) = value.as_array_mut()
        {
            items.retain(|item| !contains_hidden_reference(item, allowed));
        }
        project_links(value, allowed)
    });
}

// Choices carry labels, grants and prerequisites alongside their target.
// Hide an inaccessible option as a unit and keep its siblings.
fn project_links(value: &mut Value, allowed: &HashSet<String>) -> bool {
    if hidden_reference(value, allowed) {
        return false;
    }
    match value {
        Value::Array(values) => values.retain_mut(|value| project_links(value, allowed)),
        Value::Object(object) => {
            if object
                .values()
                .any(|child| hidden_reference(child, allowed))
            {
                return false;
            }
            project_fields(object, allowed);
            if let (Some(min), Some(max), Some(options)) = (
                object.get("min").and_then(Value::as_u64),
                object.get("max").and_then(Value::as_u64),
                object.get("options").and_then(Value::as_array),
            ) {
                let selectable = options.len() as u64;
                if selectable == 0 || selectable < min {
                    return false;
                }
                if max > selectable {
                    object.insert("max".into(), json!(selectable));
                }
            }
        }
        _ => {}
    }
    true
}

fn project_table(
    fields: &mut Map<String, Value>,
    allowed: &HashSet<String>,
    readable: &HashSet<String>,
    language: &str,
) -> bool {
    let restricted_label = if language == "it" {
        "Esito riservato"
    } else {
        "Restricted outcome"
    };
    let mut has_restricted_outcome = false;
    if let Some(rows) = fields.get_mut("rows").and_then(Value::as_array_mut) {
        for row in rows.iter_mut().filter_map(Value::as_object_mut) {
            let Some(references) = row.get_mut("references").and_then(Value::as_array_mut) else {
                continue;
            };
            let restricted = references.iter().any(|reference| {
                hidden_reference(reference, allowed) && hidden_reference(reference, readable)
            });
            references.retain(|reference| !hidden_reference(reference, allowed));
            if references.is_empty() {
                row.remove("references");
            }
            if restricted {
                has_restricted_outcome = true;
                // The raw cells can contain the hidden title, alias, or source tag.
                // Keep the cell count and the original structured roll intervals.
                if let Some(cells) = row.get_mut("cells").and_then(Value::as_array_mut) {
                    cells.fill(json!(""));
                    if let Some(last) = cells.last_mut() {
                        *last = json!(restricted_label);
                    }
                }
            }
        }
    }
    if has_restricted_outcome {
        // Imported tables also carry unstructured copies of their outcomes.
        fields.remove("notes");
    }
    has_restricted_outcome
}

pub(super) async fn get(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, String)>,
    headers: HeaderMap,
    Query(query): Query<DetailQuery>,
) -> Result<Json<Value>> {
    let (mut tx, viewer) = context(&db, &headers, campaign, false).await?;
    let lang = language(&mut tx, viewer.account, query.lang.as_deref()).await?;
    let mut detail: Detail = sqlx::query_as(concat!(
        include_str!("authorized_revision.sql"),
        include_str!("detail.sql"),
        include_str!("../price.sql"),
    ))
    .bind(campaign)
    .bind(viewer.account)
    .bind(viewer.dm)
    .bind(&id)
    .bind(query.release_id)
    .bind(query.revision)
    .bind(&lang)
    .bind(query.pack_id.as_deref())
    .bind(query.pack_version.as_deref())
    .bind(query.include_links.unwrap_or(false))
    .fetch_one(&mut *tx)
    .await?;
    let entry = &mut detail.entry.0;
    if query.physical_total.is_some() && !viewer.dm {
        return Err(Problem::forbidden());
    }
    let response = if matches!(query.projection, Some(Projection::Vtt)) {
        if query.physical_total.is_some() {
            return Err(Problem::bad(
                "Il totale fisico si consulta nella voce della tabella.",
            ));
        }
        let token = creature_token(entry).ok_or_else(Problem::missing)?;
        json!({"id":token.entry_id, "releaseId":detail.summary["releaseId"],
            "revision":token.revision,"name":detail.summary["name"], "language":detail.summary["language"],
            "vtt":{"size":token.size,"tokenAsset":token.token_asset,"footprint":token.footprint}})
    } else {
        let allowed = detail.allowed_targets.into_iter().collect();
        let equipment_rule = detail.summary["packId"]
            .as_str()
            .zip(detail.summary["version"].as_str())
            .and_then(|(pack, version)| {
                EquipmentRule::for_entry(pack, version, &entry.id, entry.revision)
            });
        if let Some(rule) = equipment_rule {
            rule.project_data(&mut entry.data);
        }
        // The root describes the authorized entry. Its independent fields,
        // such as charges and a link to a base item, are projected separately.
        let fields = entry.data.as_object_mut().ok_or_else(Problem::internal)?;
        // The separately authorized encounter action owns this declaration.
        fields.remove("encounterScenes");
        if entry.kind == "table" {
            let readable = detail.readable_table_targets.into_iter().collect();
            if project_table(fields, &allowed, &readable, &lang) {
                detail.description.clear();
            }
        } else {
            project_fields(fields, &allowed);
        }
        let has_lookup = entry.kind == "table" && entry.data.get("physicalLookup").is_some();
        if has_lookup {
            detail.summary["canLookupPhysicalTotal"] = json!(viewer.dm);
        }
        if let Some(total) = query.physical_total {
            if !has_lookup {
                return Err(Problem::bad(
                    "La voce non offre una consultazione per un totale fisico.",
                ));
            }
            let lookup = PhysicalLookup::from_data(&entry.data, "/data")
                .ok()
                .flatten()
                .ok_or_else(|| Problem::conflict("Controlla gli intervalli della tabella."))?;
            let outcome = lookup.resolve(total);
            let mut result =
                json!({"total":total,"rowIndex":outcome.as_ref().map(|value| value.row_index)});
            if outcome.is_some_and(|value| value.house_rule) {
                result["houseRule"] = json!(true);
            }
            detail.summary["physicalLookupResult"] = result;
        }
        let release_id = &detail.release_id;
        let mut illustrations = Vec::with_capacity(entry.illustrations.len());
        for (index, image) in entry.illustrations.iter().enumerate() {
            let (language, alt) = localized_alt(&image.alt, &lang).ok_or_else(Problem::internal)?;
            let url = format!(
                "/api/v1/campaigns/{campaign}/catalog/entries/{}/illustrations/{index}?releaseId={release_id}&revision={}",
                entry.id, entry.revision
            );
            illustrations.push(json!({"alt":alt,"language":language,"url":url}));
        }
        detail.summary["illustrations"] = json!(illustrations);
        detail.summary["description"] = json!(detail.description);
        if let Some(price) = detail.price {
            detail.summary["price"] = price;
        }
        detail.summary["visibility"] = json!(entry.visibility);
        detail.summary["relations"] = detail.relations;
        if query.include_links == Some(true) {
            detail.summary["links"] = detail.links;
            if entry.kind == "magic-item"
                && (requires_concrete_variant(&entry.data)
                    || equipment_rule.is_some_and(EquipmentRule::requires_concrete_variant))
            {
                detail.summary["variants"] = detail.variants;
            }
        }
        detail.summary["data"] = std::mem::take(&mut entry.data);
        detail.summary
    };
    tx.commit().await?;
    Ok(Json(response))
}

fn localized_alt<'a>(
    alt: &'a BTreeMap<String, String>,
    language: &str,
) -> Option<(&'a String, &'a String)> {
    alt.get_key_value(language)
        .or_else(|| {
            alt.iter()
                .find(|(tag, _)| tag.split('-').next() == Some(language))
        })
        .or_else(|| alt.get_key_value("en"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ImageQuery {
    release_id: Uuid,
    revision: i32,
}

pub(super) async fn illustration(
    State(db): State<PgPool>,
    Path((campaign, entry, index)): Path<(Uuid, String, u32)>,
    headers: HeaderMap,
    Query(query): Query<ImageQuery>,
) -> Result<Response> {
    let index = i32::try_from(index).map_err(|_| Problem::missing())?;
    read_image(&db, &headers, campaign, &entry, query, Some(index)).await
}

pub(super) async fn thumbnail(
    State(db): State<PgPool>,
    Path((campaign, entry)): Path<(Uuid, String)>,
    headers: HeaderMap,
    Query(query): Query<ImageQuery>,
) -> Result<Response> {
    read_image(&db, &headers, campaign, &entry, query, None).await
}

async fn read_image(
    db: &PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
    entry: &str,
    query: ImageQuery,
    illustration_index: Option<i32>,
) -> Result<Response> {
    let (mut tx, viewer) = context(db, headers, campaign, false).await?;
    // Both paths come from the manifest-bound entry at the authorized revision.
    let bytes: Vec<u8> = sqlx::query_scalar(concat!(
        include_str!("authorized_revision.sql"),
        "SELECT a.content FROM chosen c JOIN grimoria.catalog_entries e USING(release_id,entry_id)
         JOIN grimoria.catalog_assets a ON a.release_id=e.release_id AND a.path=CASE
             WHEN $7::int IS NOT NULL THEN e.entry->'illustrations'->$7::int->>'path'
             WHEN e.kind IN ('species','lineage') THEN e.entry->>'thumbnail'
         END
         WHERE $7::int IS NOT NULL OR NOT (e.entry ? 'thumbnailSource') OR EXISTS (
             SELECT FROM authorized origin
             WHERE origin.release_id=e.release_id AND origin.entry_id=e.entry->>'thumbnailSource'
         )"
    ))
    .bind(campaign)
    .bind(viewer.account)
    .bind(viewer.dm)
    .bind(entry)
    .bind(query.release_id)
    .bind(query.revision)
    .bind(illustration_index)
    .bind(None::<String>)
    .bind(None::<String>)
    .fetch_one(&mut *tx)
    .await?;
    let mime = match image::guess_format(&bytes) {
        Ok(image::ImageFormat::Png) if illustration_index.is_some() => "image/png",
        Ok(image::ImageFormat::Jpeg) if illustration_index.is_some() => "image/jpeg",
        Ok(image::ImageFormat::WebP) => "image/webp",
        _ => return Err(Problem::missing()),
    };
    tx.commit().await?;
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CONTENT_DISPOSITION, "inline"),
            (
                header::CONTENT_SECURITY_POLICY,
                "sandbox; default-src 'none'",
            ),
        ],
        bytes,
    )
        .into_response())
}
