//! The `MLflow` gateway: the standard `mlflow` client points at `/api/v1/workspaces/{ws}/mlflow` with a Loamz access token, and this
//! decides what each request may do before an upstream `MLflow` server (which is never reachable otherwise) sees it. Deny by default: only
//! the requests in [`model::route`] exist.

pub mod api;
pub mod artifacts;
pub mod door;
pub mod gateway_access;
pub mod gateway_client;
mod guard;
mod mcp_servers;
pub mod model;
mod models;
pub mod native;
mod otlp;
mod registry;
pub mod serve_files;
pub mod service;
mod skills;
mod store;
mod traces;
mod ui;
