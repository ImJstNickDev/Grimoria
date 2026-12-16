use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json,
    extract::{Path, Query, State, rejection::QueryRejection},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    GameActor, Problem, Result, Tx, begin,
    runtime::{RestHistoryVisibility, rest_history_visibility},
};

pub(crate) enum DisclosureAudience {
    Campaign,
    Character {
        character_id: Uuid,
        joined_at: OffsetDateTime,
    },
}

/// Identifies the grant whose active visibility controls the shared event.
pub(crate) struct Disclosure {
    pub field: &'static str,
    pub grant_created_at: OffsetDateTime,
    pub audience: DisclosureAudience,
    pub value: Value,
}

pub(crate) struct GameEvent {
    pub kind: &'static str,
    pub session_id: Option<Uuid>,
    pub character_id: Option<Uuid>,
    pub command_id: Option<Uuid>,
    pub before: Value,
    pub after: Value,
    pub disclosure: Option<Disclosure>,
}

pub(crate) async fn record_event(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor: &GameActor,
    event: GameEvent,
) -> Result<Uuid> {
    record_event_as(tx, campaign, Some(actor.account_id), event).await
}

pub(crate) async fn record_event_as(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    actor_id: Option<Uuid>,
    event: GameEvent,
) -> Result<Uuid> {
    let (field, created_at, audience_character, audience_joined_at, value) = match event.disclosure
    {
        Some(disclosure) => {
            let (character, joined_at) = match disclosure.audience {
                DisclosureAudience::Campaign => (None, None),
                DisclosureAudience::Character {
                    character_id,
                    joined_at,
                } => (Some(character_id), Some(joined_at)),
            };
            (
                Some(disclosure.field),
                Some(disclosure.grant_created_at),
                character,
                joined_at,
                Some(disclosure.value),
            )
        }
        None => (None, None, None, None, None),
    };
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO grimoria.game_events
            (id, campaign_id, session_id, character_id, actor_id, kind, schema_version,
             command_id, correlation_id, before_state, after_state, disclosure_field,
             disclosure_created_at, disclosure_audience_character_id,
             disclosure_audience_joined_at, disclosure_value)
         VALUES ($1, $2, $3, $4, $5, $6, 1, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
    )
    .bind(id)
    .bind(campaign)
    .bind(event.session_id)
    .bind(event.character_id)
    .bind(actor_id)
    .bind(event.kind)
    .bind(event.command_id)
    .bind(event.command_id.unwrap_or(id))
    .bind(event.before)
    .bind(event.after)
    .bind(field)
    .bind(created_at)
    .bind(audience_character)
    .bind(audience_joined_at)
    .bind(value)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct HistoryQuery {
    character_id: Option<Uuid>,
    before: Option<Uuid>,
    limit: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct HistoryRow {
    id: Uuid,
    kind: String,
    schema_version: i16,
    campaign_id: Uuid,
    occurred_at: OffsetDateTime,
    actor_id: Option<Uuid>,
    session_id: Option<Uuid>,
    character_id: Option<Uuid>,
    command_id: Option<Uuid>,
    correlation_id: Option<Uuid>,
    before: Option<Value>,
    after: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EventView {
    id: Uuid,
    kind: String,
    schema_version: i16,
    campaign_id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    occurred_at: OffsetDateTime,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    details: Option<FullDetails>,
    after: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FullDetails {
    actor_id: Uuid,
    session_id: Option<Uuid>,
    character_id: Option<Uuid>,
    command_id: Option<Uuid>,
    correlation_id: Option<Uuid>,
    before: Option<Value>,
}

impl From<HistoryRow> for EventView {
    fn from(row: HistoryRow) -> Self {
        Self {
            id: row.id,
            kind: row.kind,
            schema_version: row.schema_version,
            campaign_id: row.campaign_id,
            occurred_at: row.occurred_at,
            details: row.actor_id.map(|actor_id| FullDetails {
                actor_id,
                session_id: row.session_id,
                character_id: row.character_id,
                command_id: row.command_id,
                correlation_id: row.correlation_id,
                before: row.before,
            }),
            after: row.after,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Page {
    events: Vec<EventView>,
    next_cursor: Option<Uuid>,
}

pub(super) async fn list(
    State(pool): State<PgPool>,
    Path(campaign): Path<Uuid>,
    headers: HeaderMap,
    query: std::result::Result<Query<HistoryQuery>, QueryRejection>,
) -> Result<Json<Page>> {
    let (mut tx, actor) = begin(&pool, &headers, campaign).await?;
    let Query(query) = query.map_err(|_| Problem::bad("Parametri dello storico non validi."))?;
    let limit = query.limit.unwrap_or(25);
    if !(1..=100).contains(&limit) {
        return Err(Problem::bad(
            "Il limite dello storico deve essere compreso tra 1 e 100.",
        ));
    }

    // Scope both the page and its checkpoint before limiting. A cursor for a
    // hidden event is unusable, and its presence cannot change another page.
    let mut rows = sqlx::query_as::<_, HistoryRow>(
        r#"
        WITH eligible AS NOT MATERIALIZED (
            SELECT e.*, ($3 OR (c.account_id IS NOT DISTINCT FROM $2
                AND e.kind NOT LIKE 'narrative.%')) AS full_view
            FROM grimoria.game_events e
            LEFT JOIN grimoria.characters c ON c.campaign_id = e.campaign_id AND c.id = e.character_id
            WHERE e.campaign_id = $1 AND ($4::uuid IS NULL OR e.character_id = $4)
              AND ($3 OR NOT (e.after_state ? '_dmDetails'))
        ), visible AS NOT MATERIALIZED (
            SELECT e.* FROM eligible e
            WHERE e.full_view OR (
                $4 IS NULL AND e.disclosure_field IS NOT NULL
                AND (e.disclosure_audience_joined_at IS NULL OR e.disclosure_audience_joined_at = $7)
                AND EXISTS (
                    SELECT 1 FROM grimoria.visible_character_disclosure_grants g
                    WHERE g.campaign_id = e.campaign_id AND g.account_id = $2
                      AND g.subject_character_id = e.character_id AND g.field = e.disclosure_field
                      AND g.audience_character_id IS NOT DISTINCT FROM e.disclosure_audience_character_id
                      AND g.created_at = e.disclosure_created_at
                )
            )
        )
        SELECT id, kind, schema_version, campaign_id, occurred_at,
               CASE WHEN full_view THEN actor_id END AS actor_id,
               CASE WHEN full_view THEN session_id END AS session_id,
               CASE WHEN full_view THEN character_id END AS character_id,
               CASE WHEN full_view THEN command_id END AS command_id,
               CASE WHEN full_view THEN correlation_id END AS correlation_id,
               CASE WHEN full_view THEN before_state END AS before,
               CASE WHEN full_view THEN after_state ELSE
                   jsonb_build_object('field', disclosure_field, 'value', disclosure_value)
               END AS after
        FROM visible
        WHERE $5::uuid IS NULL OR (occurred_at, id) <
            (SELECT occurred_at, id FROM visible WHERE id = $5)
        ORDER BY occurred_at DESC, id DESC
        LIMIT $6
        "#,
    )
    .bind(campaign)
    .bind(actor.account_id)
    .bind(actor.is_dm)
    .bind(query.character_id)
    .bind(query.before)
    .bind(limit + 1)
    .bind(actor.joined_at)
    .fetch_all(&mut *tx)
    .await?;

    let next_cursor = if rows.len() > limit as usize {
        rows.pop();
        rows.last().map(|row| row.id)
    } else {
        None
    };
    if !actor.is_dm {
        let characters: BTreeSet<_> = rows
            .iter()
            .filter(|row| row.kind.starts_with("rest."))
            .filter_map(|row| row.character_id)
            .collect();
        let mut visibility = BTreeMap::<Uuid, RestHistoryVisibility>::new();
        for character in characters {
            if let Some(scope) =
                rest_history_visibility(&mut tx, campaign, &actor, character).await?
            {
                visibility.insert(character, scope);
            }
        }
        let redacted = RestHistoryVisibility::default();
        for row in &mut rows {
            if let Some(fields) = row.after.as_object_mut() {
                fields.remove("_damageProvenance");
            }
            if row.kind.starts_with("inventory.") {
                for payload in row.before.iter_mut().chain(std::iter::once(&mut row.after)) {
                    if let Some(fields) = payload.as_object_mut() {
                        fields.remove("_dmDetails");
                        fields.remove("_dmReason");
                    }
                }
            }
            if row.kind.starts_with("rest.") {
                let scope = row
                    .character_id
                    .and_then(|id| visibility.get(&id))
                    .unwrap_or(&redacted);
                if let Some(before) = &mut row.before {
                    scope.filter(before);
                }
                scope.filter(&mut row.after);
            }
        }
    }
    tx.commit().await?;
    Ok(Json(Page {
        events: rows.into_iter().map(EventView::from).collect(),
        next_cursor,
    }))
}
