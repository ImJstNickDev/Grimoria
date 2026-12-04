use std::collections::BTreeSet;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::{Viewer, context};
use crate::platform::{
    Problem, Result,
    events::{audit, changed},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Selection {
    ruleset: String,
    release_ids: Vec<Uuid>,
    expected_release_ids: Option<Vec<Uuid>>,
}

async fn selected(conn: &mut PgConnection, campaign: Uuid) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar("SELECT release_id FROM grimoria.campaign_catalog_packs WHERE campaign_id=$1 ORDER BY release_id")
        .bind(campaign).fetch_all(conn).await?)
}

async fn view(conn: &mut PgConnection, campaign: Uuid, viewer: &Viewer) -> Result<Json<Value>> {
    let release_ids = if viewer.dm {
        selected(conn, campaign).await?
    } else {
        sqlx::query_scalar("SELECT DISTINCT release_id FROM grimoria.catalog_visible_entries($1,$2,false) ORDER BY release_id")
            .bind(campaign).bind(viewer.account).fetch_all(&mut *conn).await?
    };
    let available: Vec<Value> = if viewer.dm {
        sqlx::query_scalar(
            "SELECT jsonb_build_object('id',r.id,'packId',r.pack_id,'version',r.version,'name',r.name,
                'selectable',NOT (r.homebrew AND r.pack_id LIKE 'official.%'),
                'sources',r.manifest->'sources','dependencies',ARRAY(SELECT d.dependency_release_id
                    FROM grimoria.catalog_dependencies d WHERE d.release_id=r.id ORDER BY d.dependency_release_id))
             FROM grimoria.catalog_releases r WHERE r.campaign_id IS NULL OR r.campaign_id=$1
             ORDER BY lower(r.name),r.pack_id,r.installed_at DESC,r.id"
        ).bind(campaign).fetch_all(&mut *conn).await?
    } else {
        vec![]
    };
    let mut result = json!({"ruleset":"2024","releaseIds":release_ids,"available":available});
    if viewer.dm {
        let conflicts = super::super::provenance::conflicts(conn, campaign).await?;
        if !conflicts.is_empty() {
            result["mechanicsConflicts"] = json!(conflicts);
        }
    }
    Ok(Json(result))
}

pub(super) async fn get(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, viewer) = context(&db, &headers, campaign, false).await?;
    let response = view(&mut tx, campaign, &viewer).await?;
    tx.commit().await?;
    Ok(response)
}

async fn validate(conn: &mut PgConnection, campaign: Uuid, ids: &[Uuid]) -> Result<()> {
    let (count, packs, missing_dependency, reserved_homebrew): (i64, i64, bool, bool) =
        sqlx::query_as(
            "SELECT count(*), count(DISTINCT r.pack_id),
            EXISTS (SELECT FROM grimoria.catalog_dependencies d WHERE d.release_id=ANY($2)
              AND NOT d.dependency_release_id=ANY($2)),
            count(*) FILTER (WHERE r.homebrew AND r.pack_id LIKE 'official.%') > 0
         FROM grimoria.catalog_releases r WHERE (r.campaign_id IS NULL OR r.campaign_id=$1)
           AND r.id=ANY($2)",
        )
        .bind(campaign)
        .bind(ids)
        .fetch_one(&mut *conn)
        .await?;
    if count != ids.len() as i64 || count != packs {
        return Err(Problem::bad(
            "Scegli una sola release disponibile per ciascun pacchetto.",
        ));
    }
    if reserved_homebrew {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "reserved_homebrew_namespace",
            "Sostituisci o rimuovi le release Homebrew nel namespace riservato official.",
        ));
    }
    if missing_dependency {
        return Err(Problem::conflict(
            "La selezione deve includere le release richieste come dipendenze.",
        ));
    }
    let ambiguous: bool = sqlx::query_scalar("SELECT EXISTS (SELECT FROM grimoria.catalog_selection_entries($1) GROUP BY entry_id HAVING count(*)>1)")
        .bind(ids).fetch_one(conn).await?;
    if ambiguous {
        return Err(Problem::conflict(
            "La selezione contiene identificatori di voce duplicati.",
        ));
    }
    Ok(())
}

pub(super) async fn put(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<Selection>,
) -> Result<Json<Value>> {
    let (mut tx, viewer) = context(&db, &headers, campaign, true).await?;
    viewer.require_dm()?;
    if input.ruleset != "2024" {
        return Err(Problem::bad("Il regolamento supportato è 2024."));
    }
    let before = selected(&mut tx, campaign)
        .await?
        .into_iter()
        .collect::<BTreeSet<_>>();
    if input
        .expected_release_ids
        .is_some_and(|expected| expected.into_iter().collect::<BTreeSet<_>>() != before)
    {
        return Err(Problem::new(
            StatusCode::CONFLICT,
            "catalog_lock_changed",
            "Un altro Dungeon Master ha cambiato la selezione. Riapri il confronto.",
        ));
    }
    validate(&mut tx, campaign, &input.release_ids).await?;
    sqlx::query("INSERT INTO grimoria.campaign_catalog_locks(campaign_id,ruleset) VALUES ($1,'2024') ON CONFLICT DO NOTHING")
        .bind(campaign).execute(&mut *tx).await?;
    if input.release_ids.iter().copied().collect::<BTreeSet<_>>() != before {
        sqlx::query("DELETE FROM grimoria.campaign_catalog_packs WHERE campaign_id=$1")
            .bind(campaign)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO grimoria.campaign_catalog_packs(campaign_id,pack_id,release_id)
            SELECT $1,pack_id,id FROM grimoria.catalog_releases WHERE id=ANY($2)",
        )
        .bind(campaign)
        .bind(&input.release_ids)
        .execute(&mut *tx)
        .await?;
        audit(
            &mut tx,
            viewer.account,
            Some(campaign),
            "catalog.lock.updated",
            campaign,
        )
        .await?;
        changed(&mut tx, campaign, "catalog.changed").await?;
    }
    let response = view(&mut tx, campaign, &viewer).await?;
    tx.commit().await?;
    Ok(response)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct DiffQuery {
    release_ids: String,
}

pub(super) async fn diff(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Query(query): Query<DiffQuery>,
) -> Result<Json<Value>> {
    let (mut tx, viewer) = context(&db, &headers, campaign, false).await?;
    viewer.require_dm()?;
    let ids = if query.release_ids.is_empty() {
        vec![]
    } else {
        query
            .release_ids
            .split(',')
            .map(Uuid::parse_str)
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| Problem::bad("Release non valida."))?
    };
    validate(&mut tx, campaign, &ids).await?;
    let base = selected(&mut tx, campaign).await?;
    let diff: Value = sqlx::query_scalar(include_str!("diff.sql"))
        .bind(campaign)
        .bind(&base)
        .bind(ids)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(diff))
}
