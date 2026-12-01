use axum::{
    Json, Router,
    body::{Bytes, to_bytes},
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use grimoria_compendium::{
    ValidationError,
    archive::{DecodedArchive, MAX_ARCHIVE_BYTES, decode_archive},
    parse_pack,
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::store::{self, Assessment, diagnostic};
use crate::platform::{
    Problem, Result,
    auth::{authenticate, authenticate_in},
};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/admin/catalog/releases", get(releases))
        .route("/api/v1/admin/catalog/validate", post(validate))
        .route("/api/v1/admin/catalog/install", post(install))
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct Release {
    release_id: Uuid,
    pack_id: String,
    version: String,
    name: String,
    entry_count: i64,
    campaign_count: i64,
    reference_count: i64,
    status: String,
    #[serde(with = "time::serde::rfc3339")]
    installed_at: OffsetDateTime,
}

fn owner(role: &str) -> Result<()> {
    if role == "owner" {
        Ok(())
    } else {
        Err(Problem::forbidden())
    }
}

pub(super) async fn owner_tx<'a>(
    pool: &'a PgPool,
    headers: &HeaderMap,
) -> Result<(Transaction<'a, Postgres>, Uuid)> {
    let mut tx = pool.begin().await?;
    let actor = authenticate_in(&mut tx, headers).await?;
    owner(&actor.role)?;
    Ok((tx, actor.id))
}

async fn releases(State(pool): State<PgPool>, headers: HeaderMap) -> Result<Json<Value>> {
    let (mut tx, _) = owner_tx(&pool, &headers).await?;
    let releases: Vec<Release> = sqlx::query_as(
        "SELECT counts.*, CASE WHEN campaign_count+reference_count>0 THEN 'referenced' ELSE 'installed' END AS status
         FROM (SELECT r.id AS release_id,r.pack_id,r.version,r.name,r.installed_at,
               (SELECT count(*) FROM grimoria.catalog_entries e WHERE e.release_id=r.id) AS entry_count,
               (SELECT count(*) FROM grimoria.campaign_catalog_packs p WHERE p.release_id=r.id) AS campaign_count,
               (SELECT count(*) FROM grimoria.catalog_references c WHERE c.release_id=r.id)
                 + (SELECT count(*) FROM grimoria.catalog_dependencies d
                    JOIN grimoria.catalog_releases parent ON parent.id=d.release_id
                    WHERE d.dependency_release_id=r.id AND parent.campaign_id IS NULL) AS reference_count
               FROM grimoria.catalog_releases r WHERE r.campaign_id IS NULL) counts
         ORDER BY installed_at DESC,pack_id,version",
    ).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(json!({"releases":releases})))
}

async fn validate(State(pool): State<PgPool>, request: Request) -> Result<Response> {
    submit(pool, request, false).await
}

async fn install(State(pool): State<PgPool>, request: Request) -> Result<Response> {
    submit(pool, request, true).await
}

fn decode(bytes: &[u8]) -> std::result::Result<DecodedArchive, Vec<ValidationError>> {
    let input: Value = serde_json::from_slice(bytes).map_err(|error| {
        vec![diagnostic(
            "pack.json",
            "invalid_json",
            format!(
                "JSON non valido alla riga {}, colonna {}.",
                error.line(),
                error.column()
            ),
        )]
    })?;
    if let Some(encoded) = input.get("archiveBase64") {
        let encoded = encoded
            .as_str()
            .filter(|_| input.as_object().is_some_and(|o| o.len() == 1))
            .ok_or_else(|| {
                vec![diagnostic(
                    "archive",
                    "invalid_envelope",
                    "Invia un archivio ZIP nel campo archiveBase64.",
                )]
            })?;
        if encoded.len() > MAX_ARCHIVE_BYTES.div_ceil(3) * 4 {
            return Err(vec![diagnostic(
                "archive",
                "archive_too_large",
                "L’archivio supera la dimensione consentita.",
            )]);
        }
        let bytes = STANDARD.decode(encoded).map_err(|_| {
            vec![diagnostic(
                "archive",
                "invalid_base64",
                "La codifica Base64 dell’archivio non è valida.",
            )]
        })?;
        return decode_archive(&bytes);
    }
    if bytes.len() > MAX_ARCHIVE_BYTES {
        return Err(vec![diagnostic(
            "pack.json",
            "pack_too_large",
            "Il pacchetto JSON supera la dimensione consentita.",
        )]);
    }
    let pack = parse_pack(&input)?;
    let assets = Default::default();
    store::verify_pack_assets(&pack, &assets).map_err(|error| vec![error])?;
    Ok(DecodedArchive { pack, assets })
}

fn file(error: &ValidationError) -> &str {
    // Schema diagnostics address the combined JSON document with JSON Pointers.
    // The archive reader identifies a physical member directly, including rejected names.
    if error.code == "unexpected_member" {
        return &error.path;
    }
    match error.path.split('/').nth(1) {
        Some("manifest") => "manifest.json",
        Some("entries") => "entries.json",
        _ if error.path.is_empty() || error.path.starts_with('/') => "pack.json",
        _ => &error.path,
    }
}

fn rejected(errors: Vec<ValidationError>, installing: bool, mut report: Value) -> Response {
    let status = if !installing {
        StatusCode::OK
    } else if store::conflict(&errors) {
        StatusCode::CONFLICT
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    mark_invalid(&mut report, errors);
    (status, Json(report)).into_response()
}

pub(super) fn mark_invalid(report: &mut Value, errors: Vec<ValidationError>) {
    let errors: Vec<_> = errors
        .into_iter()
        .map(|e| json!({"file":file(&e),"path":e.path,"code":e.code,"message":e.message}))
        .collect();
    report["status"] = json!("invalid");
    report["valid"] = json!(false);
    report["errors"] = json!(errors);
}

pub(super) fn pack_report(decoded: &DecodedArchive) -> Value {
    json!({"name":decoded.pack.manifest.name,"packId":decoded.pack.manifest.id,
        "version":decoded.pack.manifest.version,"entryCount":decoded.pack.entries.len(),"valid":true,"errors":[]})
}

pub(super) async fn read_upload(pool: &PgPool, request: Request) -> Result<(HeaderMap, Bytes)> {
    let (parts, body) = request.into_parts();
    // Check access before buffering uploads. Recheck it under lock for the actual operation.
    owner(&authenticate(pool, &parts.headers).await?.role)?;
    let bytes = to_bytes(body, MAX_ARCHIVE_BYTES.div_ceil(3) * 4 + 1024)
        .await
        .map_err(|_| {
            Problem::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                "Il file supera la dimensione consentita.",
            )
        })?;
    Ok((parts.headers, bytes))
}

pub(super) async fn decode_upload(
    bytes: impl AsRef<[u8]> + Send + 'static,
) -> Result<std::result::Result<DecodedArchive, Vec<ValidationError>>> {
    tokio::task::spawn_blocking(move || decode(bytes.as_ref()))
        .await
        .map_err(|_| Problem::internal())
}

async fn submit(pool: PgPool, request: Request, installing: bool) -> Result<Response> {
    let (headers, bytes) = read_upload(&pool, request).await?;
    let decoded = match decode_upload(bytes).await? {
        Ok(pack) => pack,
        Err(errors) => return Ok(rejected(errors, installing, json!({}))),
    };
    let (mut tx, _) = owner_tx(&pool, &headers).await?;
    let mut report = pack_report(&decoded);
    match store::assess_upload(&mut tx, &decoded, installing).await? {
        Assessment::Invalid(errors) => Ok(rejected(errors, installing, report)),
        Assessment::Valid(candidate) => {
            let existing = candidate.existing();
            if installing {
                report["releaseId"] = json!(candidate.write(&mut tx).await?);
            }
            report["status"] = json!(if installing || existing {
                "installed"
            } else {
                "candidate"
            });
            tx.commit().await?;
            Ok(Json(report).into_response())
        }
    }
}
