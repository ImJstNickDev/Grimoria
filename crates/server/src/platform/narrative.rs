//! RTDungeon's library, individual Program, inventory, and publication receipts.
mod content;
mod engine;
pub use engine::work_engine;
pub(super) use engine::{PhysicalResult, apply_physical_result, lock_roll_run};
mod library;
mod program;

use axum::{
    Json, Router,
    extract::rejection::{JsonRejection, QueryRejection},
    routing::get,
};
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{Problem, Result, events, game, narrative_notices};

pub use program::playback::work_playback;

pub(super) use content::{compendium_title, publication_title};

type Tx<'a> = Transaction<'a, Postgres>;
type Actor = game::GameActor;

const PROGRAM_CHANGED: &str = "narrative.program";
const LIBRARY_CHANGED: &str = "narrative.library";

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

pub(super) fn routes() -> Router<PgPool> {
    Router::new().nest(
        "/api/v1/campaigns/{campaign}/narrative",
        Router::new()
            .merge(engine::routes())
            .route("/clock", get(program::playback::clock))
            .route(
                "/program/{publication}/playback/{instance}",
                axum::routing::put(program::playback::control),
            )
            .route(
                "/program/{publication}/playback/{instance}/device",
                axum::routing::put(program::playback::report),
            )
            .route(
                "/program/{publication}/playback/{instance}/devices",
                get(program::playback::devices),
            )
            .route("/program", get(program::overview).post(program::publish))
            .route(
                "/program/{publication}",
                axum::routing::put(program::change),
            )
            .route("/library", get(library::list).post(library::save))
            .route("/library/{document}", get(library::detail))
            .route("/publications", get(program::publications))
            .route("/publications/{publication}", get(program::publication))
            .route("/inventory", get(program::inventory))
            .route("/inventory/sessions", get(program::sessions))
            .route("/inventory/{publication}", get(program::publication))
            .route(
                "/inventory/{publication}/receipt",
                axum::routing::put(program::receipt),
            ),
    )
}

fn require_dm(actor: &Actor) -> Result<()> {
    if actor.is_dm {
        Ok(())
    } else {
        Err(Problem::forbidden())
    }
}

fn input<T>(body: std::result::Result<Json<T>, JsonRejection>) -> Result<T> {
    body.map(|Json(body)| body)
        .map_err(|_| Problem::bad("Richiesta RTDungeon non valida."))
}

fn query<T>(query: std::result::Result<axum::extract::Query<T>, QueryRejection>) -> Result<T> {
    query
        .map(|axum::extract::Query(value)| value)
        .map_err(|_| Problem::bad("Filtri RTDungeon non validi."))
}

fn page_limit(limit: Option<i64>) -> Result<i64> {
    let limit = limit.unwrap_or(24);
    if !(1..=48).contains(&limit) {
        return Err(Problem::bad(
            "Scegli un massimo di 48 risultati per pagina.",
        ));
    }
    Ok(limit)
}

fn search_text(value: Option<&str>) -> Result<&str> {
    let value = value.unwrap_or_default().trim();
    if value.contains('\0') || value.chars().count() > 160 {
        return Err(Problem::bad(
            "La ricerca può contenere fino a 160 caratteri.",
        ));
    }
    Ok(value)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Page<T> {
    items: Vec<T>,
    next_cursor: Option<Uuid>,
}

pub(super) async fn changed(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    players: &[Uuid],
    kind: &str,
) -> Result<()> {
    let recipients = sqlx::query_scalar(
        "SELECT m.account_id FROM grimoria.memberships m
         JOIN grimoria.accounts a ON a.id = m.account_id AND NOT a.suspended
         WHERE m.campaign_id = $1 AND m.revoked_at IS NULL
           AND (m.role = 'dm' OR m.account_id = ANY($2))
         ORDER BY m.account_id",
    )
    .bind(campaign)
    .bind(players)
    .fetch_all(&mut **tx)
    .await?;
    for recipient in recipients {
        events::changed_for(tx, campaign, recipient, kind).await?;
    }
    Ok(())
}
