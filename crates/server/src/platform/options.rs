mod registry;
mod settings;

use axum::{Json, Router, extract::rejection::JsonRejection, routing::get};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::{Problem, Result, auth::Actor, campaigns};

pub use registry::{module_available_tx, require_module, require_module_tx};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/settings/me",
            get(settings::get_personal).put(settings::put_personal),
        )
        .route(
            "/api/v1/admin/settings",
            get(settings::get_instance).put(settings::put_instance),
        )
        .route(
            "/api/v1/campaigns/{campaign}/settings",
            get(settings::get_campaign).put(settings::put_campaign),
        )
        .route("/api/v1/admin/modules", get(registry::get_instance))
        .route(
            "/api/v1/admin/modules/{module}",
            axum::routing::put(registry::put_instance),
        )
        .route(
            "/api/v1/campaigns/{campaign}/modules",
            get(registry::get_campaign),
        )
        .route(
            "/api/v1/campaigns/{campaign}/modules/{module}",
            axum::routing::put(registry::put_campaign),
        )
}

fn json_input<T>(input: std::result::Result<Json<T>, JsonRejection>, message: &str) -> Result<T> {
    input
        .map(|Json(value)| value)
        .map_err(|_| Problem::bad(message))
}

fn require_admin(role: &str) -> Result<()> {
    match role {
        "owner" | "admin" => Ok(()),
        _ => Err(Problem::forbidden()),
    }
}

async fn require_dm_tx(
    tx: &mut Transaction<'_, Postgres>,
    campaign: Uuid,
    actor: &Actor,
) -> Result<()> {
    match campaigns::role_in(tx, campaign, actor.id).await?.as_str() {
        "dm" => Ok(()),
        _ => Err(Problem::forbidden()),
    }
}
