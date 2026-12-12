//! Character construction and already activated sheets share the Platform character ID.
mod catalog;
pub(in crate::platform) use catalog::{proficiency_catalog, tool_options, visible_tool};
mod drafts;
mod initial_state;
mod language_permission;
mod legacy_printing;
mod lifecycle;
mod migration;
mod performance;
mod policy;
pub(super) mod profile;
mod projection;
pub(in crate::platform) mod rest_preparation;
pub(in crate::platform) mod runtime_statistics;
pub(in crate::platform) mod storage;
mod transcription;

const REST_PROFICIENCY_ADVANCEMENTS: &str = "restProficiencyAdvancements";

use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::get,
};
use grimoria_compendium::builder::AdvancementProficiency;
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use std::collections::BTreeMap;
use uuid::Uuid;

use super::Result;

fn saved_proficiency_advancements(
    state: &Value,
) -> Result<BTreeMap<u8, Vec<AdvancementProficiency>>> {
    state
        .get(REST_PROFICIENCY_ADVANCEMENTS)
        .map(BTreeMap::deserialize)
        .transpose()
        .map(|saved| saved.unwrap_or_default())
        .map_err(|_| super::Problem::internal())
}

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/builder/catalog",
            get(catalog::list),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/sheet",
            get(get_sheet),
        )
        .merge(drafts::routes())
        .merge(language_permission::routes())
        .merge(lifecycle::routes())
        .merge(legacy_printing::routes())
        .merge(migration::routes())
        .merge(policy::routes())
        .merge(transcription::routes())
}

async fn get_sheet(
    State(pool): State<PgPool>,
    Path((campaign, character)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<storage::Sheet>> {
    let (mut tx, viewer) = storage::context(&pool, &headers, campaign).await?;
    let response =
        storage::sheet(&mut tx, campaign, viewer.account, viewer.is_dm, character).await?;
    tx.commit().await?;
    Ok(Json(response))
}
