use axum::{
    Json,
    extract::{Path, Query, State, rejection::QueryRejection},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{Problem, Result, active_scope, auth, query_value, read_transaction};

pub async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    campaign: Option<Uuid>,
    action: &str,
    subject: Uuid,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO grimoria.audit_entries (id, actor_id, campaign_id, action, subject_id)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(Uuid::new_v4())
    .bind(actor)
    .bind(campaign)
    .bind(action)
    .bind(subject)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AuditEntry {
    id: Uuid,
    actor_id: Uuid,
    campaign_id: Option<Uuid>,
    pub(super) action: String,
    subject_id: Uuid,
    occurred_at: String,
}

#[derive(Serialize)]
pub(super) struct AuditPage {
    entries: Vec<AuditEntry>,
}

#[derive(Deserialize)]
pub(super) struct PageQuery {
    before: Option<Uuid>,
}

pub(super) async fn instance_audit(
    State(pool): State<PgPool>,
    headers: HeaderMap,
    query: std::result::Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<AuditPage>> {
    let before = query_value(query)?.before;
    let actor = auth::authenticate(&pool, &headers).await?;
    let entries = read_audit(&pool, actor.id, None, before).await?;
    Ok(Json(AuditPage { entries }))
}

pub(super) async fn campaign_audit(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    query: std::result::Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<AuditPage>> {
    let before = query_value(query)?.before;
    let actor = auth::authenticate(&pool, &headers).await?;
    let entries = read_audit(&pool, actor.id, Some(campaign), before).await?;
    Ok(Json(AuditPage { entries }))
}

pub(super) async fn read_audit(
    pool: &PgPool,
    actor: Uuid,
    campaign: Option<Uuid>,
    before: Option<Uuid>,
) -> Result<Vec<AuditEntry>> {
    let mut tx = read_transaction(pool).await?;
    if let Some(campaign) = campaign {
        let (role, _) = active_scope(&mut tx, campaign, actor).await?;
        if role != "dm" {
            return Err(Problem::forbidden());
        }
    } else {
        let authorized: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM grimoria.accounts
             WHERE id = $1 AND NOT suspended AND role IN ('owner', 'admin'))",
        )
        .bind(actor)
        .fetch_one(&mut *tx)
        .await?;
        if !authorized {
            return Err(Problem::forbidden());
        }
    }
    let entries = sqlx::query_as::<_, (Uuid, Uuid, Option<Uuid>, String, Uuid, String)>(
        r#"SELECT e.id, e.actor_id, e.campaign_id, e.action, e.subject_id,
                  to_char(e.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
           FROM grimoria.audit_entries e
           WHERE (e.campaign_id = $1 OR (e.campaign_id IS NULL AND $1 IS NULL))
             AND ($2::uuid IS NULL OR (e.occurred_at, e.id) < (
                 SELECT cursor.occurred_at, cursor.id FROM grimoria.audit_entries cursor
                 WHERE cursor.id = $2 AND cursor.campaign_id IS NOT DISTINCT FROM $1
             ))
           ORDER BY e.occurred_at DESC, e.id DESC LIMIT 100"#,
    )
    .bind(campaign)
    .bind(before)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(
        |(id, actor_id, campaign_id, action, subject_id, occurred_at)| AuditEntry {
            id,
            actor_id,
            campaign_id,
            action,
            subject_id,
            occurred_at,
        },
    )
    .collect();
    tx.commit().await?;
    Ok(entries)
}
