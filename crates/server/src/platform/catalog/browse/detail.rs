use std::collections::HashSet;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::HeaderMap,
};
use grimoria_compendium::{Entry, domain_schema::creature_token};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use super::{context, language};
use crate::platform::{Problem, Result};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DetailQuery {
    lang: Option<String>,
    release_id: Option<Uuid>,
    revision: Option<i32>,
    projection: Option<Projection>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Projection {
    Detail,
    Vtt,
}

#[derive(FromRow)]
struct Detail {
    summary: Value,
    description: String,
    entry: sqlx::types::Json<Entry>,
    allowed_targets: Vec<String>,
    relations: Value,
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
                || object
                    .values()
                    .any(|v| contains_hidden_reference(v, allowed))
        }
        _ => false,
    }
}

// Rows and choices carry labels, cell text, grants and prerequisites alongside
// their target. Hide an inaccessible option as a unit and keep its siblings.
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
            object.retain(|field, value| {
                if matches!(
                    field.as_str(),
                    "rows" | "options" | "prerequisites" | "modifiers" | "grants"
                ) && let Some(items) = value.as_array_mut()
                {
                    items.retain(|item| !contains_hidden_reference(item, allowed));
                }
                project_links(value, allowed)
            });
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

pub(super) async fn get(
    State(db): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, String)>,
    headers: HeaderMap,
    Query(query): Query<DetailQuery>,
) -> Result<Json<Value>> {
    let (mut tx, viewer) = context(&db, &headers, campaign, false).await?;
    let lang = language(&mut tx, viewer.account, query.lang.as_deref()).await?;
    let mut detail: Detail = sqlx::query_as(include_str!("detail.sql"))
        .bind(campaign)
        .bind(viewer.account)
        .bind(viewer.dm)
        .bind(&id)
        .bind(query.release_id)
        .bind(lang)
        .bind(query.revision)
        .fetch_one(&mut *tx)
        .await?;
    let entry = &mut detail.entry.0;
    let response = if matches!(query.projection, Some(Projection::Vtt)) {
        let token = creature_token(entry).ok_or_else(Problem::missing)?;
        json!({"id":token.entry_id, "releaseId":detail.summary["releaseId"],
            "revision":token.revision,"name":detail.summary["name"], "language":detail.summary["language"],
            "vtt":{"size":token.size,"tokenAsset":token.token_asset,"footprint":token.footprint}})
    } else {
        let allowed = detail.allowed_targets.into_iter().collect();
        if !project_links(&mut entry.data, &allowed) {
            entry.data = json!({});
        }
        detail.summary["description"] = json!(detail.description);
        detail.summary["visibility"] = json!(entry.visibility);
        detail.summary["data"] = std::mem::take(&mut entry.data);
        detail.summary["relations"] = detail.relations;
        detail.summary
    };
    tx.commit().await?;
    Ok(Json(response))
}
