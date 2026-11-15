//! Loamz Data server. `kernel` is what everything shares; `governance` is the only door; `storage` is what it opens.

pub mod ai;
pub mod bi;
pub mod compute;
pub mod governance;
pub mod kernel;
pub mod metrics;
pub mod storage;
pub mod work;

use std::sync::Arc;

use axum::Router;
use kernel::{error::Error, http::Routes, state::Shared};

/// The catalog database's migrations, one set for `SQLite` and `Postgres`.
pub static MIGRATIONS: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Every route the server has. The tests hold this list to the `OpenAPI` document.
#[must_use]
pub fn routes() -> Routes {
    kernel::system::routes()
        .merge(metrics::routes())
        .merge(governance::orgs::api::routes())
        .merge(governance::workspaces::api::routes())
        .merge(governance::catalogs::api::routes())
        .merge(governance::lineage::api::routes())
        .merge(governance::iam::api::routes())
        .merge(governance::audit::api::routes())
        .merge(governance::lifecycle::api::routes())
        .merge(storage::locations::api::routes())
        .merge(storage::volumes::api::routes())
        .merge(storage::tables::api::routes())
        .merge(compute::api::routes())
        .merge(compute::connections::api::routes())
        .merge(compute::functions::api::routes())
        .merge(compute::kernels::api::routes())
        .merge(compute::knowledge::api::routes())
        .merge(compute::pipelines::api::routes())
        .merge(compute::pipelines::door::routes())
        .merge(compute::pipelines::overview::routes())
        .merge(compute::pipelines::quality::routes())
        .merge(work::superset::door::routes())
        .merge(work::queries::api::routes())
        .merge(work::alerts::api::routes())
        .merge(ai::mlflow::api::routes())
        .merge(ai::mlflow::door::routes())
        .merge(ai::gateway::door::routes())
        .merge(ai::gateway::endpoints::routes())
        .merge(ai::gateway::api::routes())
}

/// The router, and the `(method, path)` pairs it serves.
pub fn router(app: Shared) -> (Router, Vec<(&'static str, String)>) {
    let (router, seen) = routes().into_parts();
    // Unknown paths get the same problem document as every other error.
    let router = router
        .layer(axum::extract::DefaultBodyLimit::disable())
        .fallback(|| async { Error::NotFound("no such route".into()) })
        .layer(axum::middleware::from_fn(storage::locations::api::no_store))
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            kernel::http::limit_body,
        ))
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            metrics::count,
        ))
        .with_state(app);
    (router, seen)
}

#[must_use]
pub fn shared(app: kernel::state::App) -> Shared {
    Arc::new(app)
}
