use axum::{
    Json,
    extract::{Path, Query, State},
    http::HeaderMap,
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use super::{context, language};
use crate::platform::{Problem, Result};

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    q: Option<String>,
    source: Option<String>,
    kind: Option<String>,
    lang: Option<String>,
    offset: Option<u32>,
    limit: Option<u32>,
}

pub(super) async fn get(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<Search>,
) -> Result<Json<Value>> {
    let (mut tx, viewer) = context(&db, &headers, campaign, false).await?;
    let lang = language(&mut tx, viewer.account, query.lang.as_deref()).await?;
    let q = query.q.as_deref().unwrap_or("").trim();
    if q.chars().count() > 256 || q.contains('\0') {
        return Err(Problem::bad("Testo di ricerca non valido."));
    }
    let limit = query.limit.unwrap_or(50);
    if !(1..=200).contains(&limit) {
        return Err(Problem::bad("La pagina può contenere da 1 a 200 voci."));
    }
    let response: Value = sqlx::query_scalar(include_str!("search.sql"))
        .bind(campaign)
        .bind(viewer.account)
        .bind(viewer.dm)
        .bind(lang)
        .bind(q)
        .bind(query.kind.filter(|s| !s.is_empty()))
        .bind(query.source.filter(|s| !s.is_empty()))
        .bind(i64::from(limit))
        .bind(i64::from(query.offset.unwrap_or_default()))
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(response))
}
