//! Versioned compendium shared by instance administration and campaign views.
mod browse;
mod homebrew;
mod install;
mod store;

use axum::Router;
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    install::routes()
        .merge(browse::routes())
        .merge(homebrew::routes())
}
