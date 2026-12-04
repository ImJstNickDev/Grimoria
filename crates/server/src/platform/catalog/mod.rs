//! Versioned compendium shared by instance administration and campaign views.
mod batch;
mod browse;
mod homebrew;
mod install;
pub(super) mod provenance;
mod store;
pub(super) mod transcribed_item;

use axum::Router;
use sqlx::PgPool;

pub use batch::{maintain_import_batches, work_import_batches};

pub(super) fn routes() -> Router<PgPool> {
    install::routes()
        .merge(batch::routes())
        .merge(browse::routes())
        .merge(homebrew::routes())
}
