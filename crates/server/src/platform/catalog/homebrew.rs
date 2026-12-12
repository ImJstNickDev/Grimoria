//! Campaign-scoped working copies. Only canonical, validated packs reach the catalog.
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::platform::{
    Problem, Result,
    auth::{self, Actor},
    campaigns, events, options,
};

#[path = "homebrew_assets.rs"]
mod assets;
#[path = "operational_grants.rs"]
mod operational_grants;
#[path = "homebrew_publish.rs"]
mod release;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/campaigns/{campaign}/catalog/drafts",
            get(list).post(create),
        )
        .route(
            "/api/v1/campaigns/{campaign}/catalog/drafts/{draft}",
            get(read).put(update).delete(remove),
        )
        .route(
            "/api/v1/campaigns/{campaign}/catalog/drafts/{draft}/duplicate",
            post(duplicate_draft),
        )
        .route(
            "/api/v1/campaigns/{campaign}/catalog/drafts/duplicate",
            post(duplicate_entry),
        )
        .route(
            "/api/v1/campaigns/{campaign}/catalog/review",
            post(release::review),
        )
        .route(
            "/api/v1/campaigns/{campaign}/catalog/publish",
            post(release::publish),
        )
        .route(
            "/api/v1/campaigns/{campaign}/catalog/entries/{entry}/revelations",
            get(recipients),
        )
        .route(
            "/api/v1/campaigns/{campaign}/catalog/entries/{entry}/revelations/{account}",
            put(reveal).delete(conceal),
        )
        .route(
            "/api/v1/campaigns/{campaign}/characters/{character}/catalog/operational-grants",
            get(operational_grants::list).put(operational_grants::set),
        )
}

async fn dm_transaction(
    pool: &PgPool,
    campaign: Uuid,
    headers: &HeaderMap,
) -> Result<(Transaction<'static, Postgres>, Actor)> {
    dm_transaction_with_lock(pool, campaign, headers, false).await
}

async fn dm_transaction_with_lock(
    pool: &PgPool,
    campaign: Uuid,
    headers: &HeaderMap,
    changes_visibility: bool,
) -> Result<(Transaction<'static, Postgres>, Actor)> {
    let mut tx = pool.begin().await?;
    let actor = auth::authenticate_in(&mut tx, headers).await?;
    if changes_visibility {
        // Take the write lock before role_in locks the campaign for sharing.
        // Builder writes then keep authorized catalog visibility through commit.
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM grimoria.campaigns WHERE id=$1 FOR NO KEY UPDATE",
        )
        .bind(campaign)
        .fetch_one(&mut *tx)
        .await?;
    }
    if campaigns::role_in(&mut tx, campaign, actor.id).await? != "dm" {
        return Err(Problem::forbidden());
    }
    options::require_module_tx(&mut tx, campaign, "compendium").await?;
    Ok((tx, actor))
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
struct Draft {
    id: Uuid,
    version: i32,
    entry: Value,
    provenance: Option<Value>,
    published_release_id: Option<Uuid>,
}

impl Draft {
    fn check_version(&self, expected: i32) -> Result<()> {
        if self.version != expected {
            return Err(Problem::conflict(
                "La bozza è cambiata. Riaprila per vedere la versione corrente.",
            ));
        }
        Ok(())
    }

    fn editable(&self, expected: i32) -> Result<()> {
        self.check_version(expected)?;
        if self.published_release_id.is_some() {
            return Err(Problem::conflict("La bozza è già pubblicata."));
        }
        Ok(())
    }
}

async fn locked_draft(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    id: Uuid,
) -> Result<Draft> {
    Ok(sqlx::query_as(
        "SELECT id,version,entry,provenance,published_release_id FROM grimoria.homebrew_drafts
         WHERE campaign_id=$1 AND id=$2 FOR UPDATE",
    )
    .bind(campaign)
    .bind(id)
    .fetch_one(&mut **tx)
    .await?)
}

async fn list(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>> {
    let (mut tx, _) = dm_transaction(&pool, campaign, &headers).await?;
    let drafts = sqlx::query_as::<_, Draft>(
        "SELECT id,version,entry,provenance,published_release_id FROM grimoria.homebrew_drafts
         WHERE campaign_id=$1 ORDER BY updated_at DESC, id",
    )
    .bind(campaign)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"drafts":drafts})))
}

async fn read(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<Draft>> {
    let (mut tx, _) = dm_transaction(&pool, campaign, &headers).await?;
    let draft = locked_draft(&mut tx, campaign, id).await?;
    tx.commit().await?;
    Ok(Json(draft))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewDraft {
    entry: Value,
}

fn check_object(entry: &Value) -> Result<()> {
    if !entry.is_object() {
        return Err(Problem::bad("La voce deve contenere un oggetto JSON."));
    }
    grimoria_compendium::check_text_encoding(entry)
        .map_err(|error| Problem::bad(&format!("{} · {}", error.path, error.message)))?;
    Ok(())
}

async fn insert(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    author: Uuid,
    entry: Value,
    provenance: Option<Value>,
) -> Result<Draft> {
    check_object(&entry)?;
    Ok(sqlx::query_as(
        "INSERT INTO grimoria.homebrew_drafts(id,campaign_id,created_by,entry,provenance)
         VALUES ($1,$2,$3,$4,$5) RETURNING id,version,entry,provenance,published_release_id",
    )
    .bind(Uuid::new_v4())
    .bind(campaign)
    .bind(author)
    .bind(entry)
    .bind(provenance)
    .fetch_one(&mut **tx)
    .await?)
}

async fn create(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<NewDraft>,
) -> Result<(StatusCode, Json<Draft>)> {
    let (mut tx, actor) = dm_transaction(&pool, campaign, &headers).await?;
    let draft = insert(&mut tx, campaign, actor.id, body.entry, None).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(draft)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    version: i32,
    entry: Value,
}

async fn update(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(body): Json<Edit>,
) -> Result<Json<Draft>> {
    let (mut tx, _) = dm_transaction(&pool, campaign, &headers).await?;
    let draft = locked_draft(&mut tx, campaign, id).await?;
    draft.editable(body.version)?;
    check_object(&body.entry)?;
    let result = sqlx::query_as(
        "UPDATE grimoria.homebrew_drafts SET version=version+1, entry=$2, updated_at=clock_timestamp()
         WHERE id=$1 RETURNING id,version,entry,provenance,published_release_id",
    ).bind(id).bind(body.entry).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(result))
}

#[derive(Deserialize)]
struct Version {
    version: i32,
}

async fn remove(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Query(body): Query<Version>,
) -> Result<StatusCode> {
    let (mut tx, _) = dm_transaction(&pool, campaign, &headers).await?;
    locked_draft(&mut tx, campaign, id)
        .await?
        .editable(body.version)?;
    sqlx::query("DELETE FROM grimoria.homebrew_drafts WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct DraftCopy {
    version: i32,
    entry_id: String,
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct CatalogCopy {
    release_id: Uuid,
    origin_entry_id: String,
    entry_id: String,
    source: String,
}

fn copy_entry(mut entry: Value, id: String, source: String, origin: Option<Uuid>) -> Result<Value> {
    let kind = entry["kind"]
        .as_str()
        .ok_or_else(|| Problem::bad("La bozza di origine deve avere una categoria."))?;
    let prefix = format!("{kind}.{source}.");
    let component = |value: &str| {
        value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && value.split('-').all(|segment| {
                !segment.is_empty()
                    && segment
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
    };
    if entry["id"] == id || !component(&source) || !id.strip_prefix(&prefix).is_some_and(component)
    {
        return Err(Problem::bad(
            "Indica un nuovo identificativo nel formato categoria.fonte.nome.",
        ));
    }
    if origin.is_some() {
        let target = entry["id"].clone();
        let relations = entry["relations"]
            .as_array_mut()
            .ok_or_else(Problem::internal)?;
        // The immediate catalog origin retains its own ancestry.
        relations.retain(|relation| relation["kind"] != "variantOf");
        relations.push(json!({"kind":"variantOf","target":target}));
    }
    entry["id"] = json!(id);
    entry["source"] = json!(source);
    entry["revision"] = json!(1);
    // A cross-entry image grant is bound to the original release.
    let fields = entry.as_object_mut().ok_or_else(Problem::internal)?;
    if fields.remove("thumbnailSource").is_some() {
        fields.remove("thumbnail");
    }
    Ok(entry)
}

async fn duplicate_draft(
    State(pool): State<PgPool>,
    Path((campaign, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(body): Json<DraftCopy>,
) -> Result<(StatusCode, Json<Draft>)> {
    let (mut tx, actor) = dm_transaction(&pool, campaign, &headers).await?;
    let draft = locked_draft(&mut tx, campaign, id).await?;
    draft.check_version(body.version)?;
    let origin = if let Some(release) = draft.published_release_id {
        json!({"releaseId":release,"draftId":id})
    } else {
        json!({"draftId":id})
    };
    let mut provenance = origin;
    provenance["draftVersion"] = json!(draft.version);
    provenance["entryId"] = draft.entry["id"].clone();
    provenance["revision"] = draft.entry["revision"].clone();
    provenance["source"] = draft.entry["source"].clone();
    let source_entry = if let Some(release) = draft.published_release_id {
        // A published working copy may reference an inherited file which was
        // assigned a collision-free path during publication.
        sqlx::query_scalar("SELECT e.entry FROM grimoria.catalog_entries e
            JOIN grimoria.catalog_releases r ON r.id=e.release_id
            WHERE e.release_id=$1 AND e.entry_id=$2 AND (r.campaign_id IS NULL OR r.campaign_id=$3)")
            .bind(release).bind(draft.entry["id"].as_str()).bind(campaign)
            .fetch_one(&mut *tx).await?
    } else {
        if let Some(anchor) = assets::origin(&draft) {
            provenance["catalogOrigin"] = json!(anchor);
        }
        draft.entry
    };
    let entry = copy_entry(
        source_entry,
        body.entry_id,
        body.source,
        draft.published_release_id,
    )?;
    let result = insert(&mut tx, campaign, actor.id, entry, Some(provenance)).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(result)))
}

async fn locked_catalog_entry(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    release: Uuid,
    entry: &str,
) -> Result<Value> {
    Ok(sqlx::query_scalar(
        "SELECT entry FROM grimoria.campaign_catalog_entries
         WHERE campaign_id=$1 AND release_id=$2 AND entry_id=$3",
    )
    .bind(campaign)
    .bind(release)
    .bind(entry)
    .fetch_one(&mut **tx)
    .await?)
}

async fn duplicate_entry(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<CatalogCopy>,
) -> Result<(StatusCode, Json<Draft>)> {
    let (mut tx, actor) = dm_transaction(&pool, campaign, &headers).await?;
    let origin =
        locked_catalog_entry(&mut tx, campaign, body.release_id, &body.origin_entry_id).await?;
    let provenance = json!({"entryId":body.origin_entry_id,"source":origin["source"],"revision":origin["revision"],"releaseId":body.release_id});
    let entry = copy_entry(origin, body.entry_id, body.source, Some(body.release_id))?;
    let draft = insert(&mut tx, campaign, actor.id, entry, Some(provenance)).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(draft)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RevealRelease {
    release_id: Uuid,
}

async fn recipients(
    State(pool): State<PgPool>,
    Path((campaign, entry)): Path<(Uuid, String)>,
    headers: HeaderMap,
    Query(query): Query<RevealRelease>,
) -> Result<Json<Value>> {
    let (mut tx, _) = dm_transaction(&pool, campaign, &headers).await?;
    locked_catalog_entry(&mut tx, campaign, query.release_id, &entry).await?;
    let ids = sqlx::query_scalar::<_, Uuid>(
        "SELECT g.account_id FROM grimoria.catalog_entry_revelations g
         JOIN grimoria.memberships m USING(campaign_id,account_id)
         JOIN grimoria.accounts a ON a.id=m.account_id
         WHERE g.campaign_id=$1 AND g.release_id=$2 AND g.entry_id=$3
           AND m.revoked_at IS NULL AND NOT a.suspended AND m.joined_at=g.membership_joined_at
         ORDER BY g.account_id",
    )
    .bind(campaign)
    .bind(query.release_id)
    .bind(entry)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"accountIds":ids})))
}

async fn reveal(
    State(pool): State<PgPool>,
    Path((campaign, entry, account)): Path<(Uuid, String, Uuid)>,
    headers: HeaderMap,
    Query(body): Query<RevealRelease>,
) -> Result<StatusCode> {
    let (mut tx, actor) = dm_transaction_with_lock(&pool, campaign, &headers, true).await?;
    let definition = locked_catalog_entry(&mut tx, campaign, body.release_id, &entry).await?;
    if definition["visibility"] != "dm" {
        return Err(Problem::bad("La voce è già pubblica."));
    }
    let epoch = sqlx::query_scalar::<_, time::OffsetDateTime>(
        "SELECT m.joined_at FROM grimoria.memberships m JOIN grimoria.accounts a ON a.id=m.account_id
         WHERE m.campaign_id=$1 AND m.account_id=$2 AND m.revoked_at IS NULL AND NOT a.suspended",
    ).bind(campaign).bind(account).fetch_one(&mut *tx).await?;
    let affected = sqlx::query(
        "INSERT INTO grimoria.catalog_entry_revelations AS grant_row(campaign_id,account_id,release_id,entry_id,membership_joined_at)
         VALUES ($1,$2,$3,$4,$5)
         ON CONFLICT(campaign_id,account_id,release_id,entry_id) DO UPDATE SET membership_joined_at=EXCLUDED.membership_joined_at
         WHERE grant_row.membership_joined_at <> EXCLUDED.membership_joined_at",
    ).bind(campaign).bind(account).bind(body.release_id).bind(entry).bind(epoch).execute(&mut *tx).await?;
    if affected.rows_affected() > 0 {
        events::audit(
            &mut tx,
            actor.id,
            Some(campaign),
            "catalog.revealed",
            body.release_id,
        )
        .await?;
        events::invalidate_for(&mut tx, campaign, account).await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn conceal(
    State(pool): State<PgPool>,
    Path((campaign, entry, account)): Path<(Uuid, String, Uuid)>,
    headers: HeaderMap,
    Query(body): Query<RevealRelease>,
) -> Result<StatusCode> {
    let (mut tx, actor) = dm_transaction_with_lock(&pool, campaign, &headers, true).await?;
    let operational: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM grimoria.catalog_entries e JOIN grimoria.catalog_releases r ON r.id=e.release_id
         WHERE (e.release_id,e.entry_id)=($1,$2) AND (r.campaign_id IS NULL OR r.campaign_id=$3) AND e.operational)",
    ).bind(body.release_id).bind(&entry).bind(campaign).fetch_one(&mut *tx).await?;
    if operational {
        return Err(Problem::missing());
    }
    let removed = sqlx::query(
        "DELETE FROM grimoria.catalog_entry_revelations WHERE campaign_id=$1 AND account_id=$2 AND release_id=$3 AND entry_id=$4",
    ).bind(campaign).bind(account).bind(body.release_id).bind(entry).execute(&mut *tx).await?;
    if removed.rows_affected() > 0 {
        events::audit(
            &mut tx,
            actor.id,
            Some(campaign),
            "catalog.concealed",
            body.release_id,
        )
        .await?;
        events::changed_for(&mut tx, campaign, account, "catalog.concealed").await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
