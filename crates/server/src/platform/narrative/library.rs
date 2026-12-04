use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, QueryRejection},
    },
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool, types::Json as DbJson};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    Actor, LIBRARY_CHANGED, Page, Problem, Result, Tx, changed,
    content::{Content, ContentView, EditorLayout, Kind},
    input,
    narrative_notices::begin,
    page_limit, query, require_dm, search_text,
};
use crate::platform::game;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LibraryQuery {
    q: Option<String>,
    kind: Option<Kind>,
    before: Option<Uuid>,
    limit: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DetailQuery {
    before: Option<Uuid>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SaveDraft {
    #[serde(flatten)]
    command: game::CommandMeta,
    expected_membership_epoch: Uuid,
    document_id: Option<Uuid>,
    expected_revision: Option<Uuid>,
    content: Content,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedDraft {
    id: Uuid,
    revision: Uuid,
}

#[derive(FromRow)]
struct DraftRow {
    id: Uuid,
    revision: Uuid,
    content: DbJson<Content>,
    updated_at: OffsetDateTime,
}

#[derive(FromRow)]
struct RevisionRow {
    id: Uuid,
    content: DbJson<Content>,
    created_at: OffsetDateTime,
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct PublicationSummary {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Revision {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    content: ContentView,
    publications: Vec<PublicationSummary>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Document {
    id: Uuid,
    revision: Uuid,
    content: ContentView,
    #[serde(with = "time::serde::rfc3339")]
    updated_at: OffsetDateTime,
    revisions: Vec<Revision>,
    next_revision_cursor: Option<Uuid>,
}

pub(super) async fn list(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    filters: std::result::Result<Query<LibraryQuery>, QueryRejection>,
) -> Result<Json<Page<Document>>> {
    let (mut tx, actor) = begin(&pool, &headers, campaign).await?;
    require_dm(&actor)?;
    let filters = query(filters)?;
    let search = search_text(filters.q.as_deref())?;
    let limit = page_limit(filters.limit)?;
    let mut rows: Vec<DraftRow> = sqlx::query_as(
        "SELECT id, draft_revision AS revision, updated_at,
                content - 'markdown' - 'references' - 'experience' - 'editorLayout' AS content
         FROM grimoria.narrative_documents d
         WHERE campaign_id = $1 AND ($2::text IS NULL OR content->>'kind' = $2)
           AND ($3 = '' OR
                strpos(lower(concat_ws(' ',content->>'title',content->>'markdown')), lower($3)) > 0)
           AND ($4::uuid IS NULL OR (updated_at,id) < (
               SELECT cursor.updated_at,cursor.id FROM grimoria.narrative_documents cursor
               WHERE cursor.campaign_id = d.campaign_id AND cursor.id = $4
           ))
         ORDER BY updated_at DESC,id DESC LIMIT $5",
    )
    .bind(campaign)
    .bind(filters.kind.map(Kind::as_str))
    .bind(search)
    .bind(filters.before)
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?;
    let next_cursor = if rows.len() > limit as usize {
        rows.pop();
        rows.last().map(|row| row.id)
    } else {
        None
    };
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(project_draft(&mut tx, campaign, &actor, row, false).await?);
    }
    tx.commit().await?;
    Ok(Json(Page { items, next_cursor }))
}

pub(super) async fn detail(
    State(pool): State<PgPool>,
    Path((campaign, document)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    filters: std::result::Result<Query<DetailQuery>, QueryRejection>,
) -> Result<Json<Document>> {
    let (mut tx, actor) = begin(&pool, &headers, campaign).await?;
    require_dm(&actor)?;
    let before = query(filters)?.before;
    let row = sqlx::query_as(
        "SELECT id, draft_revision AS revision, updated_at, content
         FROM grimoria.narrative_documents WHERE campaign_id = $1 AND id = $2",
    )
    .bind(campaign)
    .bind(document)
    .fetch_one(&mut *tx)
    .await?;
    let mut view = project_draft(&mut tx, campaign, &actor, row, true).await?;
    let mut revisions: Vec<RevisionRow> = sqlx::query_as(
        "SELECT id, content, created_at FROM grimoria.narrative_revisions r
         WHERE campaign_id = $1 AND document_id = $2 AND NOT engine_output AND ($3::uuid IS NULL OR (created_at,id) < (
             SELECT cursor.created_at,cursor.id FROM grimoria.narrative_revisions cursor
             WHERE cursor.campaign_id = r.campaign_id AND cursor.document_id = r.document_id
               AND cursor.id = $3
         ))
         ORDER BY created_at DESC,id DESC LIMIT 13",
    )
    .bind(campaign)
    .bind(document)
    .bind(before)
    .fetch_all(&mut *tx)
    .await?;
    if revisions.len() > 12 {
        revisions.pop();
        view.next_revision_cursor = revisions.last().map(|row| row.id);
    }
    let ids: Vec<_> = revisions.iter().map(|row| row.id).collect();
    let mut publications = publication_summaries(&mut tx, campaign, &ids).await?;
    for revision in revisions {
        view.revisions.push(Revision {
            id: revision.id,
            created_at: revision.created_at,
            content: revision
                .content
                .0
                .project(&mut tx, campaign, &actor, true)
                .await?,
            publications: publications.remove(&revision.id).unwrap_or_default(),
        });
    }
    tx.commit().await?;
    Ok(Json(view))
}

async fn project_draft(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &Actor,
    row: DraftRow,
    details: bool,
) -> Result<Document> {
    Ok(Document {
        id: row.id,
        revision: row.revision,
        content: row.content.0.project(tx, campaign, actor, details).await?,
        updated_at: row.updated_at,
        revisions: Vec::new(),
        next_revision_cursor: None,
    })
}

async fn publication_summaries(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    revisions: &[Uuid],
) -> Result<BTreeMap<Uuid, Vec<PublicationSummary>>> {
    let rows: Vec<(Uuid, Uuid, OffsetDateTime)> = sqlx::query_as(
        "SELECT picked.revision_id, p.id, p.created_at
         FROM unnest($2::uuid[]) AS picked(revision_id)
         CROSS JOIN LATERAL (
             SELECT id, created_at FROM grimoria.narrative_publications
             WHERE campaign_id = $1 AND revision_id = picked.revision_id
             ORDER BY created_at DESC,id DESC LIMIT 25
         ) p
         ORDER BY p.created_at DESC,p.id DESC",
    )
    .bind(campaign)
    .bind(revisions)
    .fetch_all(&mut **tx)
    .await?;
    let mut grouped: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (revision_id, id, created_at) in rows {
        grouped
            .entry(revision_id)
            .or_default()
            .push(PublicationSummary { id, created_at });
    }
    Ok(grouped)
}

pub(super) async fn save(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    body: std::result::Result<Json<SaveDraft>, JsonRejection>,
) -> Result<Json<SavedDraft>> {
    let (mut tx, actor) = begin(&pool, &headers, campaign).await?;
    require_dm(&actor)?;
    let mut request = input(body)?;
    game::require_enrollment(&actor, request.expected_membership_epoch)?;
    request.content.clean()?;
    if let Some(result) = game::reserve(
        &mut tx,
        campaign,
        &actor,
        &request.command,
        "narrative.draft.save",
        &request,
    )
    .await?
    {
        return Ok(Json(
            serde_json::from_value(result).map_err(|_| Problem::internal())?,
        ));
    }
    request
        .content
        .validate_assets(&mut tx, campaign, false)
        .await?;
    request
        .content
        .validate_references(&mut tx, campaign, &actor)
        .await?;
    let revision = Uuid::new_v4();
    let id = match (request.document_id, request.expected_revision) {
        (None, None) => {
            let id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO grimoria.narrative_documents (id,campaign_id,author_id,draft_revision,content)
                 VALUES ($1,$2,$3,$4,$5)",
            )
            .bind(id)
            .bind(campaign)
            .bind(actor.account_id)
            .bind(revision)
            .bind(DbJson(&request.content))
            .execute(&mut *tx)
            .await?;
            id
        }
        (Some(id), Some(expected)) => {
            let (current, layout): (Uuid, Option<DbJson<EditorLayout>>) = sqlx::query_as(
                "SELECT draft_revision, content->'editorLayout' FROM grimoria.narrative_documents
                 WHERE campaign_id = $1 AND id = $2 FOR UPDATE",
            )
            .bind(campaign)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            require_revision(current, expected)?;
            // Older clients omit the layout when saving a document.
            if request.content.kind == Kind::Experience && request.content.editor_layout.is_none() {
                request.content.editor_layout = layout.map(|value| value.0);
            }
            sqlx::query(
                "UPDATE grimoria.narrative_documents SET draft_revision = $3, content = $4,
                    updated_at = clock_timestamp()
                 WHERE campaign_id = $1 AND id = $2",
            )
            .bind(campaign)
            .bind(id)
            .bind(revision)
            .bind(DbJson(&request.content))
            .execute(&mut *tx)
            .await?;
            id
        }
        _ => return Err(Problem::bad("Indica la revisione della bozza.")),
    };
    let result = SavedDraft { id, revision };
    game::complete(&mut tx, campaign, &actor, &request.command, &result).await?;
    changed(&mut tx, campaign, &[], LIBRARY_CHANGED).await?;
    tx.commit().await?;
    Ok(Json(result))
}

pub(super) fn require_revision(current: Uuid, expected: Uuid) -> Result<()> {
    if current != expected {
        return Err(Problem::conflict(
            "La bozza è cambiata. Riaprila prima di riprovare.",
        ));
    }
    Ok(())
}
