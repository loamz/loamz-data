//! External database and `SaaS` connections and data ingestion (0020).
//!
//! A workspace's admins manage connections to external databases and services.
//! Secrets are stored by reference in `OpenBao` and never returned in the API.
//! Jobs and ingestion steps access connections through the runner's egress door.

pub mod api;
pub mod model;
pub mod service;
mod store;
