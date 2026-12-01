mod detail;
mod lock;
mod search;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::platform::{
    Problem, Result, auth::authenticate_in, campaigns, options::require_module_tx,
};

pub(super) fn routes() -> Router<PgPool> {
    Router::new().nest(
        "/api/v1/campaigns/{campaign}/catalog",
        Router::new()
            .route("/lock", get(lock::get).put(lock::put))
            .route("/diff", get(lock::diff))
            .route("/language", get(get_language).put(put_language))
            .route("/search", get(search::get))
            .route("/entries/{entry}", get(detail::get))
            .route("/entries/{entry}/thumbnail", get(detail::thumbnail))
            .route(
                "/entries/{entry}/illustrations/{index}",
                get(detail::illustration),
            ),
    )
}

struct Viewer {
    account: Uuid,
    dm: bool,
}

impl Viewer {
    fn require_dm(&self) -> Result<()> {
        if self.dm {
            Ok(())
        } else {
            Err(Problem::forbidden())
        }
    }
}

async fn context<'a>(
    db: &'a PgPool,
    headers: &HeaderMap,
    campaign: Uuid,
    change_lock: bool,
) -> Result<(Transaction<'a, Postgres>, Viewer)> {
    let mut tx = db.begin().await?;
    let actor = authenticate_in(&mut tx, headers).await?;
    if change_lock {
        // Acquire the write lock before role_in takes its shared campaign lock.
        // Lock replacements, membership revocations and reads then serialize.
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM grimoria.campaigns WHERE id=$1 FOR NO KEY UPDATE",
        )
        .bind(campaign)
        .fetch_one(&mut *tx)
        .await?;
    }
    let dm = campaigns::role_in(&mut tx, campaign, actor.id).await? == "dm";
    require_module_tx(&mut tx, campaign, "compendium").await?;
    Ok((
        tx,
        Viewer {
            account: actor.id,
            dm,
        },
    ))
}

fn valid_language(language: &str) -> Result<&str> {
    match language {
        "it" | "en" => Ok(language),
        _ => Err(Problem::bad("Scegli una lingua disponibile: it oppure en.")),
    }
}

async fn language(db: &mut PgConnection, account: Uuid, requested: Option<&str>) -> Result<String> {
    if let Some(value) = requested {
        return Ok(valid_language(value)?.to_owned());
    }
    Ok(sqlx::query_scalar(
        "SELECT coalesce((SELECT language FROM grimoria.catalog_language_preferences WHERE account_id=$1),'it')"
    ).bind(account).fetch_one(db).await?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LanguageInput {
    language: String,
}

async fn get_language(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, viewer) = context(&db, &headers, campaign, false).await?;
    let language = language(&mut tx, viewer.account, None).await?;
    tx.commit().await?;
    Ok(Json(json!({"language":language})))
}

async fn put_language(
    State(db): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<LanguageInput>,
) -> Result<Json<Value>> {
    let (mut tx, viewer) = context(&db, &headers, campaign, false).await?;
    let selected = valid_language(&input.language)?;
    sqlx::query(
        "INSERT INTO grimoria.catalog_language_preferences(account_id,language) VALUES($1,$2)
        ON CONFLICT(account_id) DO UPDATE SET language=EXCLUDED.language",
    )
    .bind(viewer.account)
    .bind(selected)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"language":selected})))
}
