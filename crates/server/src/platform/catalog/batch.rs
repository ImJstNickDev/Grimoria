//! Owner uploads are staged independently. Catalog changes are applied in dependency
//! order under one transaction, using the same assessment as a single installation.

mod jobs;

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use grimoria_compendium::Dependency;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Acquire, ConnectOptions, PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{
    install::{decode_upload, mark_invalid, owner_tx, pack_report, read_upload},
    store::{self, Assessment, diagnostic},
};
use crate::platform::{Problem, Result};

pub use jobs::work_import_batches;

const MAX_FILES: i32 = 128;
const PROGRESS_TIMEOUT: Duration = Duration::from_secs(2);

type Tx<'a> = Transaction<'a, Postgres>;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/admin/catalog/batches/{id}/files/{index}",
            post(stage),
        )
        .route("/api/v1/admin/catalog/batches/{id}/progress", get(progress))
        .route(
            "/api/v1/admin/catalog/batches/{id}/start",
            post(jobs::start),
        )
        .route(
            "/api/v1/admin/catalog/batches/{id}/validate",
            post(validate),
        )
        .route("/api/v1/admin/catalog/batches/{id}/install", post(install))
}

#[derive(Clone, Copy)]
struct Batch {
    owner: Uuid,
    id: Uuid,
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Progress {
    status: String,
    completed: i32,
    total: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    report: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    http_status: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    file_count: i32,
}

#[derive(sqlx::FromRow)]
struct Staged {
    file_index: i32,
    report: Value,
    dependencies: sqlx::types::Json<Vec<Dependency>>,
}

#[derive(sqlx::FromRow)]
struct BatchState {
    install_report: Option<Value>,
    job_file_count: Option<i32>,
    job_http_status: Option<i16>,
}

impl Batch {
    async fn state(
        self,
        tx: &mut Tx<'_>,
        lock: bool,
    ) -> std::result::Result<BatchState, sqlx::Error> {
        let query = if lock {
            "SELECT install_report,job_file_count,job_http_status FROM grimoria.catalog_import_batches
             WHERE owner_id=$1 AND id=$2 AND expires_at > statement_timestamp() FOR NO KEY UPDATE"
        } else {
            "SELECT install_report,job_file_count,job_http_status FROM grimoria.catalog_import_batches
             WHERE owner_id=$1 AND id=$2 AND expires_at > statement_timestamp()"
        };
        sqlx::query_as(query)
            .bind(self.owner)
            .bind(self.id)
            .fetch_one(&mut **tx)
            .await
    }

    async fn update_progress(
        self,
        connection: &mut PgConnection,
        status: &str,
        completed: i32,
        total: i32,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO grimoria.catalog_import_progress(owner_id,batch_id,status,completed,total)
             VALUES($1,$2,$3,$4,$5) ON CONFLICT (owner_id,batch_id) DO UPDATE
             SET status=EXCLUDED.status,completed=EXCLUDED.completed,total=EXCLUDED.total",
        )
        .bind(self.owner)
        .bind(self.id)
        .bind(status)
        .bind(completed)
        .bind(total)
        .execute(connection)
        .await?;
        Ok(())
    }

    async fn notify(
        self,
        connection: &mut Option<PgConnection>,
        phase: &str,
        completed: i32,
        total: i32,
    ) {
        if let Some(mut observer) = connection.take()
            && let Ok(Ok(())) = tokio::time::timeout(
                PROGRESS_TIMEOUT,
                self.update_progress(&mut observer, phase, completed, total),
            )
            .await
        {
            *connection = Some(observer);
        }
    }
}

async fn expire(tx: &mut Tx<'_>, owner: Uuid) -> Result<()> {
    sqlx::query(
        "WITH expired AS (
            SELECT id FROM grimoria.catalog_import_batches
            WHERE owner_id=$1 AND expires_at <= statement_timestamp()
            FOR UPDATE SKIP LOCKED
         ) DELETE FROM grimoria.catalog_import_batches b USING expired e
           WHERE b.owner_id=$1 AND b.id=e.id",
    )
    .bind(owner)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn maintain_import_batches(pool: PgPool) {
    let mut timer = tokio::time::interval(Duration::from_secs(3600));
    loop {
        timer.tick().await;
        if let Err(error) = sqlx::query(
            "WITH expired AS (
                SELECT owner_id,id FROM grimoria.catalog_import_batches
                WHERE expires_at <= statement_timestamp() FOR UPDATE SKIP LOCKED
             ) DELETE FROM grimoria.catalog_import_batches b USING expired e
               WHERE (b.owner_id,b.id)=(e.owner_id,e.id)",
        )
        .execute(&pool)
        .await
        {
            let _ = Problem::from(error);
        }
    }
}

async fn stage(
    State(pool): State<PgPool>,
    Path((id, index)): Path<(Uuid, i32)>,
    request: Request,
) -> Result<Json<Value>> {
    let (headers, bytes) = read_upload(&pool, request).await?;
    if !(0..MAX_FILES).contains(&index) {
        return Err(Problem::bad(
            "Indice del file fuori dall’intervallo consentito.",
        ));
    }
    let digest_bytes = bytes.clone();
    let digest = tokio::task::spawn_blocking(move || Sha256::digest(&digest_bytes))
        .await
        .map_err(|_| Problem::internal())?;
    let (mut report, dependencies, body) = match decode_upload(bytes.clone()).await? {
        Ok(decoded) => {
            let mut report = pack_report(&decoded);
            report["status"] = json!("staged");
            (report, decoded.pack.manifest.dependencies, Some(bytes))
        }
        Err(mut errors) => {
            // An invalid ZIP member name can contain a literal NUL. Keep the
            // diagnostic readable and representable in PostgreSQL JSONB.
            for error in &mut errors {
                error.path = error.path.replace('\0', "�");
                error.message = error.message.replace('\0', "�");
            }
            let mut report = json!({});
            mark_invalid(&mut report, errors);
            (report, vec![], None)
        }
    };
    report["index"] = json!(index);
    let (mut tx, owner) = owner_tx(&pool, &headers).await?;
    let batch = Batch { owner, id };
    expire(&mut tx, owner).await?;
    sqlx::query(
        "INSERT INTO grimoria.catalog_import_batches(owner_id,id) VALUES($1,$2) ON CONFLICT DO NOTHING",
    )
    .bind(owner)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let state = batch.state(&mut tx, true).await?;
    let previous: Option<(Vec<u8>, Value)> = sqlx::query_as(
        "SELECT digest,report FROM grimoria.catalog_import_files
         WHERE owner_id=$1 AND batch_id=$2 AND file_index=$3",
    )
    .bind(owner)
    .bind(id)
    .bind(index)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((previous_digest, previous_report)) = previous {
        if previous_digest != &digest[..] {
            return Err(Problem::conflict(
                "Per questo indice è già stato ricevuto un altro file.",
            ));
        }
        tx.commit().await?;
        return Ok(Json(previous_report));
    }
    if state.install_report.is_some() || state.job_file_count.is_some() {
        return Err(Problem::conflict(
            "La selezione di questa importazione è già stata confermata.",
        ));
    }
    sqlx::query(
        "INSERT INTO grimoria.catalog_import_files(owner_id,batch_id,file_index,digest,body,report,dependencies)
         VALUES($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(owner)
    .bind(id)
    .bind(index)
    .bind(&digest[..])
    .bind(body.as_deref())
    .bind(&report)
    .bind(sqlx::types::Json(dependencies))
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE grimoria.catalog_import_batches SET expires_at=statement_timestamp() + interval '24 hours'
         WHERE owner_id=$1 AND id=$2",
    )
    .bind(owner)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let count: i32 = sqlx::query_scalar(
        "SELECT count(*)::int FROM grimoria.catalog_import_files WHERE owner_id=$1 AND batch_id=$2",
    )
    .bind(owner)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    batch
        .update_progress(&mut tx, "staged", count, count)
        .await?;
    tx.commit().await?;
    Ok(Json(report))
}

async fn progress(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Progress>> {
    let (mut tx, owner) = owner_tx(&pool, &headers).await?;
    let current = sqlx::query_as(
        "WITH active AS (
             SELECT p.status,p.completed,p.total,b.job_file_count,b.job_http_status,b.install_report
             FROM grimoria.catalog_import_progress p
             JOIN grimoria.catalog_import_batches b ON (b.owner_id,b.id)=(p.owner_id,p.batch_id)
             WHERE b.owner_id=$1 AND b.id=$2 AND b.expires_at > statement_timestamp()
         ), unlocked AS (
             SELECT id FROM grimoria.catalog_import_batches
             WHERE owner_id=$1 AND id=$2 AND EXISTS(SELECT 1 FROM active WHERE status IN ('validating','installing'))
             FOR NO KEY UPDATE SKIP LOCKED
         ), staged AS (
             SELECT count(*)::int AS files FROM unlocked JOIN grimoria.catalog_import_files f
             ON f.owner_id=$1 AND f.batch_id=unlocked.id HAVING count(*) > 0
         ), snapshot AS (
             SELECT *, job_file_count IS NOT NULL AND job_http_status IS NULL
                 AND (status <> 'installing' OR staged.files IS NOT NULL) AS queued
             FROM active LEFT JOIN staged ON true
         )
         SELECT CASE WHEN job_http_status=503 THEN 'failed' WHEN queued THEN 'queued'
                     WHEN files IS NOT NULL THEN 'staged' ELSE status END AS status,
                CASE WHEN queued OR job_http_status=503 THEN 0 ELSE COALESCE(files,completed) END AS completed,
                COALESCE(job_file_count,files,total) AS total,
                CASE WHEN job_http_status IS NOT NULL THEN install_report END AS report,
                job_http_status AS http_status,
                CASE WHEN job_http_status=503 THEN jsonb_build_object('code','import_retryable',
                    'message','L’importazione è stata interrotta. Riprova per riavviarla.') END AS error
         FROM snapshot",
    )
    .bind(owner)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(current))
}

async fn validate(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(selection): Json<Selection>,
) -> Result<Response> {
    finish(pool, id, headers, selection.file_count, false).await
}

async fn install(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(selection): Json<Selection>,
) -> Result<Response> {
    finish(pool, id, headers, selection.file_count, true).await
}

async fn finish(
    pool: PgPool,
    id: Uuid,
    headers: HeaderMap,
    count: i32,
    installing: bool,
) -> Result<Response> {
    let (mut tx, owner) = owner_tx(&pool, &headers).await?;
    check_count(count)?;
    let batch = Batch { owner, id };
    expire(&mut tx, owner).await?;
    let state = batch.state(&mut tx, true).await?;
    if let Some(report) = state.install_report {
        check_selection(
            state
                .job_file_count
                .unwrap_or_else(|| report_count(&report)),
            count,
        )?;
        let status = if installing {
            StatusCode::from_u16(state.job_http_status.unwrap_or(200) as u16)
                .map_err(|_| Problem::internal())?
        } else {
            StatusCode::OK
        };
        tx.commit().await?;
        return Ok((status, Json(report)).into_response());
    }
    if state.job_file_count.is_some() {
        return Err(Problem::conflict(
            "Usa lo stato dell’importazione avviata per seguirne l’esito.",
        ));
    }
    let (status, report) = evaluate(&pool, &mut tx, batch, count, installing).await?;
    tx.commit().await?;
    Ok((status, Json(report)).into_response())
}

fn check_count(count: i32) -> Result<()> {
    if (1..=MAX_FILES).contains(&count) {
        Ok(())
    } else {
        Err(Problem::bad("Seleziona da 1 a 128 file per importazione."))
    }
}

fn check_selection(expected: i32, requested: i32) -> Result<()> {
    if expected == requested {
        Ok(())
    } else {
        Err(Problem::conflict(
            "Questa importazione è associata a un’altra selezione.",
        ))
    }
}

fn report_count(report: &Value) -> i32 {
    report["files"]
        .as_array()
        .map_or(0, |files| files.len() as i32)
}

async fn evaluate(
    pool: &PgPool,
    tx: &mut Tx<'_>,
    batch: Batch,
    count: i32,
    installing: bool,
) -> Result<(StatusCode, Value)> {
    let Batch { owner, id } = batch;
    let staged: Vec<Staged> = sqlx::query_as(
        "SELECT file_index,report,dependencies FROM grimoria.catalog_import_files
         WHERE owner_id=$1 AND batch_id=$2 ORDER BY file_index",
    )
    .bind(owner)
    .bind(id)
    .fetch_all(&mut **tx)
    .await?;
    let (mut files, order) = prepare(staged, count);
    store::lock_writes(tx).await?;
    let phase = if installing {
        "installing"
    } else {
        "validating"
    };
    // There is only one connection publishing progress at a time under the catalog
    // lock. A dedicated connection cannot starve on a pool full of waiting writers.
    let mut progress = tokio::time::timeout(PROGRESS_TIMEOUT, pool.connect_options().connect())
        .await
        .ok()
        .and_then(std::result::Result::ok);
    let mut completed = count - order.len() as i32;
    batch.notify(&mut progress, phase, completed, count).await;

    // New releases are visible to later packs in this savepoint. Validation and
    // failure roll it back with the same checks as a real install.
    let mut catalog = tx.begin().await?;
    let mut releases = BTreeMap::new();
    let mut conflict = false;
    for index in order {
        let body: Vec<u8> = sqlx::query_scalar(
            "SELECT body FROM grimoria.catalog_import_files WHERE owner_id=$1 AND batch_id=$2 AND file_index=$3",
        )
        .bind(owner)
        .bind(id)
        .bind(index)
        .fetch_one(&mut *catalog)
        .await?;
        let decoded = decode_upload(body)
            .await?
            .map_err(|_| Problem::internal())?;
        let file = files.get_mut(&index).ok_or_else(Problem::internal)?;
        match store::assess_upload(&mut catalog, &decoded, false).await? {
            Assessment::Invalid(errors) => {
                conflict |= store::conflict(&errors);
                mark_invalid(file, errors);
            }
            Assessment::Valid(candidate) => {
                let existing = candidate.existing();
                file["status"] = json!(if existing { "installed" } else { "candidate" });
                file["alreadyInstalled"] = json!(existing);
                releases.insert(index, candidate.write(&mut catalog).await?);
            }
        }
        completed += 1;
        batch.notify(&mut progress, phase, completed, count).await;
    }

    let valid = files.values().all(|file| file["valid"] == true);
    let publish = valid && installing;
    if publish {
        catalog.commit().await?;
        for (index, file) in &mut files {
            file["releaseId"] = json!(releases[index]);
            file["status"] = json!("installed");
        }
    } else {
        catalog.rollback().await?;
    }
    let status = match (valid, installing) {
        (true, true) => "installed",
        (true, false) => "candidate",
        (false, _) => "invalid",
    };
    let files: Vec<_> = files.into_values().collect();
    let report = json!({"status":status,"valid":valid,"files":files,"errors":[]});
    if publish {
        sqlx::query(
            "UPDATE grimoria.catalog_import_files SET body=NULL WHERE owner_id=$1 AND batch_id=$2",
        )
        .bind(owner)
        .bind(id)
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            "UPDATE grimoria.catalog_import_batches
             SET install_report=$3,expires_at=statement_timestamp() + interval '24 hours' WHERE owner_id=$1 AND id=$2",
        )
        .bind(owner)
        .bind(id)
        .bind(&report)
        .execute(&mut **tx)
        .await?;
    }
    batch.update_progress(tx, status, count, count).await?;
    let code = if valid || !installing {
        StatusCode::OK
    } else if conflict {
        StatusCode::CONFLICT
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    Ok((code, report))
}

fn prepare(staged: Vec<Staged>, count: i32) -> (BTreeMap<i32, Value>, Vec<i32>) {
    let mut files = BTreeMap::new();
    let mut identities = BTreeMap::<_, Vec<_>>::new();
    let mut dependencies = BTreeMap::new();
    for mut file in staged {
        let index = file.file_index;
        if index >= count {
            mark_invalid(
                &mut file.report,
                vec![diagnostic(
                    "pack.json",
                    "unexpected_file",
                    "Il file è fuori dalla selezione da importare.",
                )],
            );
        }
        if let (Some(pack), Some(version), Some(true)) = (
            file.report["packId"].as_str(),
            file.report["version"].as_str(),
            file.report["valid"].as_bool(),
        ) {
            identities
                .entry((pack.to_owned(), version.to_owned()))
                .or_default()
                .push(index);
            dependencies.insert(index, file.dependencies.0);
        }
        files.insert(index, file.report);
    }
    for index in 0..count {
        files.entry(index).or_insert_with(|| {
            let mut report = json!({"index":index});
            mark_invalid(
                &mut report,
                vec![diagnostic(
                    "pack.json",
                    "missing_file",
                    "Il file selezionato non è stato ricevuto.",
                )],
            );
            report
        });
    }

    let mut selected = BTreeMap::new();
    for (identity, indices) in identities {
        if let [index] = indices.as_slice() {
            selected.insert(identity, *index);
        } else {
            for index in indices {
                dependencies.remove(&index);
                mark_invalid(
                    files.get_mut(&index).unwrap(),
                    vec![diagnostic(
                        "/manifest/version",
                        "duplicate_release",
                        "La selezione contiene più file per la stessa release.",
                    )],
                );
            }
        }
    }
    let mut requirements: BTreeMap<_, BTreeSet<_>> = dependencies
        .into_iter()
        .map(|(index, dependencies)| {
            let required = dependencies
                .into_iter()
                .filter_map(|dep| selected.get(&(dep.id, dep.version)).copied())
                .collect();
            (index, required)
        })
        .collect();
    let mut ordered = Vec::new();
    while let Some(index) = requirements
        .iter()
        .find_map(|(&index, deps)| deps.is_empty().then_some(index))
    {
        ordered.push(index);
        requirements.remove(&index);
        for deps in requirements.values_mut() {
            deps.remove(&index);
        }
    }
    for &index in requirements.keys() {
        let (code, message) = if belongs_to_cycle(index, &requirements) {
            (
                "dependency_cycle",
                "La release è coinvolta in un ciclo di dipendenze della selezione.",
            )
        } else {
            (
                "blocked_dependency_cycle",
                "La release dipende da una release coinvolta in un ciclo della selezione.",
            )
        };
        mark_invalid(
            files.get_mut(&index).unwrap(),
            vec![diagnostic("/manifest/dependencies", code, message)],
        );
    }
    (files, ordered)
}

fn belongs_to_cycle(start: i32, unresolved: &BTreeMap<i32, BTreeSet<i32>>) -> bool {
    let mut pending: Vec<_> = unresolved[&start].iter().copied().collect();
    let mut visited = BTreeSet::new();
    while let Some(index) = pending.pop() {
        if index == start {
            return true;
        }
        if visited.insert(index) {
            pending.extend(unresolved[&index].iter().copied());
        }
    }
    false
}
