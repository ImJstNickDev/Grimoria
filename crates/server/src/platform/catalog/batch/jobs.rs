//! The saved batch doubles as the job. A database row lock is the worker claim,
//! so a process can take over after a crash without a separate lease or queue.

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde_json::{Value, json};
use sqlx::{Acquire, PgPool};
use uuid::Uuid;

use super::{
    Batch, BatchState, Selection, Tx, check_count, check_selection, evaluate, owner_tx,
    report_count,
};
use crate::platform::{Problem, Result};

const MAX_FAILURES: i32 = 3;

pub(super) async fn start(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(selection): Json<Selection>,
) -> Result<(StatusCode, Json<Value>)> {
    let (mut tx, owner) = owner_tx(&pool, &headers).await?;
    let count = selection.file_count;
    check_count(count)?;
    let batch = Batch { owner, id };
    let accepted = || (StatusCode::ACCEPTED, Json(json!({"status":"queued"})));
    // MVCC lets a replay get an immediate acknowledgement while a worker holds
    // the batch lock. Only new requests or explicitly retried failures need it.
    if is_accepted(&batch.state(&mut tx, false).await?, count)? {
        tx.commit().await?;
        return Ok(accepted());
    }
    sqlx::query("SET LOCAL lock_timeout = '250ms'")
        .execute(&mut *tx)
        .await?;
    let state = batch.state(&mut tx, true).await.map_err(|error| {
        if error
            .as_database_error()
            .and_then(|db| db.code())
            .as_deref()
            == Some("55P03")
        {
            Problem::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "import_retryable",
                "L’importazione è occupata. Riprova tra poco.",
            )
        } else {
            Problem::from(error)
        }
    })?;
    if !is_accepted(&state, count)? {
        let installed = state.install_report.is_some();
        sqlx::query(
            "UPDATE grimoria.catalog_import_batches SET job_file_count=$3,
                 job_available_at=CASE WHEN $4 THEN NULL ELSE statement_timestamp() END,
                 job_http_status=CASE WHEN $4 THEN 200 ELSE NULL END,
                 job_failures=0,expires_at=statement_timestamp() + interval '24 hours'
             WHERE owner_id=$1 AND id=$2",
        )
        .bind(owner)
        .bind(id)
        .bind(count)
        .bind(installed)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(accepted())
}

fn is_accepted(state: &BatchState, count: i32) -> Result<bool> {
    if let Some(expected) = state.job_file_count {
        check_selection(expected, count)?;
        return Ok(state.job_http_status != Some(503));
    }
    if let Some(report) = &state.install_report {
        check_selection(report_count(report), count)?;
    }
    Ok(false)
}

pub async fn work_import_batches(pool: PgPool) {
    loop {
        if !matches!(work_next(&pool).await, Ok(true)) {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
    }
}

async fn work_next(pool: &PgPool) -> Result<bool> {
    let pending: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT b.owner_id,b.id FROM grimoria.catalog_import_batches b
         JOIN grimoria.accounts a ON a.id=b.owner_id AND a.role='owner' AND NOT a.suspended
         WHERE b.job_available_at <= statement_timestamp() AND b.expires_at > statement_timestamp()
         ORDER BY b.job_available_at,b.owner_id,b.id LIMIT 16",
    )
    .fetch_all(pool)
    .await?;
    for (owner, id) in pending {
        let mut tx = pool.begin().await?;
        // Follow the same lock order as the authenticated HTTP endpoints. Only
        // the Owner identity is persisted, so the job can outlive its session.
        let allowed: Option<bool> = sqlx::query_scalar(
            "SELECT true FROM grimoria.accounts WHERE id=$1 AND role='owner' AND NOT suspended
             FOR SHARE SKIP LOCKED",
        )
        .bind(owner)
        .fetch_optional(&mut *tx)
        .await?;
        if allowed.is_none() {
            continue;
        }
        let count: Option<i32> = sqlx::query_scalar(
            "SELECT job_file_count FROM grimoria.catalog_import_batches WHERE owner_id=$1 AND id=$2
             AND job_available_at <= statement_timestamp() AND expires_at > statement_timestamp()
             FOR NO KEY UPDATE SKIP LOCKED",
        )
        .bind(owner)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(count) = count {
            perform(pool, &mut tx, Batch { owner, id }, count).await?;
            tx.commit().await?;
            return Ok(true);
        }
    }
    Ok(false)
}

async fn perform(pool: &PgPool, tx: &mut Tx<'_>, batch: Batch, count: i32) -> Result<()> {
    let mut attempt = tx.begin().await?;
    match evaluate(pool, &mut attempt, batch, count, true).await {
        Ok((status, report)) => {
            attempt.commit().await?;
            if !status.is_success() {
                sqlx::query("UPDATE grimoria.catalog_import_files SET body=NULL WHERE owner_id=$1 AND batch_id=$2")
                    .bind(batch.owner).bind(batch.id).execute(&mut **tx).await?;
            }
            sqlx::query(
                "UPDATE grimoria.catalog_import_batches SET install_report=$3,job_http_status=$4,
                     job_available_at=NULL,expires_at=statement_timestamp() + interval '24 hours'
                 WHERE owner_id=$1 AND id=$2",
            )
            .bind(batch.owner)
            .bind(batch.id)
            .bind(report)
            .bind(status.as_u16() as i16)
            .execute(&mut **tx)
            .await?;
        }
        Err(_) => {
            // Business diagnostics are final. Infrastructure failures roll back
            // everything and retry a bounded number of times with a short delay.
            attempt.rollback().await?;
            sqlx::query(
                "UPDATE grimoria.catalog_import_batches SET job_failures=job_failures+1,
                     job_http_status=CASE WHEN job_failures+1 >= $3 THEN 503 ELSE NULL END,
                     job_available_at=CASE WHEN job_failures+1 < $3 THEN statement_timestamp() + interval '2 seconds' ELSE NULL END
                 WHERE owner_id=$1 AND id=$2",
            )
            .bind(batch.owner)
            .bind(batch.id)
            .bind(MAX_FAILURES)
            .execute(&mut **tx)
            .await?;
            batch.update_progress(tx, "staged", count, count).await?;
        }
    }
    Ok(())
}
