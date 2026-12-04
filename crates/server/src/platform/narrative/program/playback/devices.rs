use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use super::{Problem, Result, SERVER_CLOCK_SQL, input, narrative_notices, now};

const OFFLINE_MS: i64 = 20_000;
const RETENTION_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Deserialize, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
enum DeviceStatus {
    Loading,
    Ready,
    Playing,
    Paused,
    AutoplayBlocked,
    AudioBlocked,
    Unavailable,
    Unsupported,
    Buffering,
    Resyncing,
    Suspended,
    Ended,
    Offline,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::platform::narrative) struct Report {
    device_id: Uuid,
    revision: i64,
    serial: i64,
    status: DeviceStatus,
    position_ms: Option<i64>,
}

pub(in crate::platform::narrative) async fn report(
    State(pool): State<PgPool>,
    Path((campaign, publication, instance)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
    body: std::result::Result<Json<Report>, JsonRejection>,
) -> Result<StatusCode> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    if actor.is_dm {
        return Err(Problem::missing());
    }
    let request = input(body)?;
    // Lock the instance before the recipient, like Program control. The second
    // read rechecks the grant after a concurrent split, replacement or revocation.
    let (revision, duration): (i64, i64) = sqlx::query_as(
        "SELECT b.revision,b.duration_ms FROM grimoria.narrative_playbacks b
         JOIN grimoria.narrative_visible_targets t ON t.playback_id=b.id
         WHERE b.campaign_id=$1 AND b.publication_id=$2 AND b.id=$3 AND t.account_id=$4 AND t.is_current
         FOR SHARE OF b",
    ).bind(campaign).bind(publication).bind(instance).bind(actor.account_id)
     .fetch_one(&mut *tx).await?;
    // Serialize the device limit on the recipient row only. Locking the view
    // itself upgrades the account lease and can deadlock with other requests.
    sqlx::query_scalar::<_, Uuid>(
        "SELECT t.account_id FROM grimoria.narrative_targets t
         WHERE t.publication_id=$1 AND t.account_id=$2 AND t.playback_id=$3 AND t.is_current
           AND EXISTS (
               SELECT FROM grimoria.narrative_visible_targets v
               WHERE (v.publication_id,v.account_id)=(t.publication_id,t.account_id)
           )
         FOR NO KEY UPDATE OF t",
    )
    .bind(publication)
    .bind(actor.account_id)
    .bind(instance)
    .fetch_one(&mut *tx)
    .await?;
    if revision != request.revision {
        return Err(Problem::conflict("La riproduzione è cambiata."));
    }
    if request.serial < 0
        || request
            .position_ms
            .is_some_and(|position| !(0..=duration).contains(&position))
    {
        return Err(Problem::bad("Stato di riproduzione non valido."));
    }
    let server = now(&mut tx).await?;
    let (count, known): (i64, bool) = sqlx::query_as(
        "SELECT count(*),coalesce(bool_or(device_id=$3),false)
         FROM grimoria.narrative_playback_devices WHERE playback_id=$1 AND account_id=$2",
    )
    .bind(instance)
    .bind(actor.account_id)
    .bind(request.device_id)
    .fetch_one(&mut *tx)
    .await?;
    if count >= 12 && !known {
        let deleted = sqlx::query(
            "DELETE FROM grimoria.narrative_playback_devices WHERE (playback_id,account_id,device_id) IN (
                SELECT playback_id,account_id,device_id FROM grimoria.narrative_playback_devices
                WHERE playback_id=$1 AND account_id=$2 AND updated_server_ms < $3
                ORDER BY updated_server_ms LIMIT 1
            )",
        ).bind(instance).bind(actor.account_id).bind(server - OFFLINE_MS)
         .execute(&mut *tx).await?;
        if deleted.rows_affected() == 0 {
            return Err(Problem::rate_limited());
        }
    }
    sqlx::query(
        "INSERT INTO grimoria.narrative_playback_devices AS d
           (playback_id,account_id,device_id,revision,serial,status,position_ms,updated_server_ms)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
         ON CONFLICT (playback_id,account_id,device_id) DO UPDATE SET
           revision=EXCLUDED.revision,serial=EXCLUDED.serial,status=EXCLUDED.status,
           position_ms=EXCLUDED.position_ms,updated_server_ms=EXCLUDED.updated_server_ms
         WHERE (d.revision,d.serial) < (EXCLUDED.revision,EXCLUDED.serial)",
    )
    .bind(instance)
    .bind(actor.account_id)
    .bind(request.device_id)
    .bind(revision)
    .bind(request.serial)
    .bind(request.status)
    .bind(request.position_ms)
    .bind(server)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::platform::narrative) struct Device {
    device_id: Uuid,
    account_id: Uuid,
    revision: i64,
    status: DeviceStatus,
    position_ms: Option<i64>,
    updated_server_ms: i64,
}

pub(in crate::platform::narrative) async fn devices(
    State(pool): State<PgPool>,
    Path((campaign, publication, instance)): Path<(Uuid, Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Vec<Device>>> {
    let (mut tx, actor) = narrative_notices::begin(&pool, &headers, campaign).await?;
    if !actor.is_dm {
        return Err(Problem::missing());
    }
    let server = now(&mut tx).await?;
    let rows = sqlx::query_as(
        "SELECT d.device_id,d.account_id,d.revision,
            CASE WHEN d.updated_server_ms<$4 THEN 'offline'
                 WHEN d.revision<>b.revision THEN 'resyncing' ELSE d.status END AS status,
            CASE WHEN d.revision=b.revision AND d.updated_server_ms >= $4 THEN d.position_ms END AS position_ms,
            d.updated_server_ms
         FROM grimoria.narrative_playback_devices d
         JOIN grimoria.narrative_playbacks b ON b.id=d.playback_id
         JOIN grimoria.narrative_visible_targets t ON t.playback_id=b.id AND t.account_id=d.account_id AND t.is_current
         WHERE b.campaign_id=$1 AND b.publication_id=$2 AND b.id=$3
         ORDER BY d.account_id,d.device_id",
    ).bind(campaign).bind(publication).bind(instance).bind(server - OFFLINE_MS).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(rows))
}

pub(super) async fn prune(pool: &PgPool) -> Result<()> {
    let server: i64 = sqlx::query_scalar(SERVER_CLOCK_SQL).fetch_one(pool).await?;
    sqlx::query("DELETE FROM grimoria.narrative_playback_devices WHERE updated_server_ms<$1")
        .bind(server - RETENTION_MS)
        .execute(pool)
        .await?;
    Ok(())
}
