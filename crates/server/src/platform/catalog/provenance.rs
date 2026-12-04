use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgConnection, types::Json};
use uuid::Uuid;

use crate::platform::{Problem, Result};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform) struct Conflict {
    kind: String,
    release_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    character_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    encounter_id: Option<Uuid>,
}

pub(in crate::platform) async fn conflicts(
    conn: &mut PgConnection,
    campaign: Uuid,
) -> Result<Vec<Conflict>> {
    let Json(rows) = sqlx::query_scalar(include_str!("provenance.sql"))
        .bind(campaign)
        .fetch_one(conn)
        .await?;
    Ok(rows)
}

pub(in crate::platform) async fn ensure_safe(
    conn: &mut PgConnection,
    campaign: Uuid,
) -> Result<()> {
    if conflicts(conn, campaign).await?.is_empty() {
        return Ok(());
    }
    Err(problem())
}

pub(in crate::platform) fn problem() -> Problem {
    Problem::new(
        StatusCode::CONFLICT,
        "catalog_provenance_conflict",
        "Le meccaniche sono sospese. Il Dungeon Master può verificare le origini nel Compendium.",
    )
}

/// A retired deposit or creature can outlast the sheet or encounter that first
/// used it. Check its provenance before putting it back into active play.
pub(in crate::platform) async fn ensure_snapshot(
    conn: &mut PgConnection,
    campaign: Uuid,
    snapshot: &Value,
) -> Result<()> {
    let ambiguous: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM grimoria.catalog_releases r
           WHERE r.homebrew AND r.pack_id LIKE 'official.%'
             AND (r.campaign_id IS NULL OR r.campaign_id=$1)
             AND jsonb_path_exists($2,
                 '$.** ? (@.packId == $pack && @.packVersion == $version || @.releaseId == $release || @.baseReleaseId == $release)',
                 jsonb_build_object('pack',r.pack_id,'version',r.version,'release',r.id::text)))",
    )
    .bind(campaign)
    .bind(snapshot)
    .fetch_one(conn)
    .await?;
    if ambiguous { Err(problem()) } else { Ok(()) }
}
