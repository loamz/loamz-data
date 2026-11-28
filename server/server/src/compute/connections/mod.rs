//! External database connections and ingestion.
//!
//! Workspace admins manage connections (`postgres`, `mysql`) whose passwords live in `OpenBao`
//! at `connections/<workspace_id>/<name>#password` and are never returned or logged.
//! Jobs reach declared connections only through the runner's egress door.

pub mod api;
pub mod model;
pub mod service;
mod store;
