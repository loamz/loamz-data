//! The AI gateway (proposal 0015): models through MLflow's gateway, governed by Loamz. `endpoints` is the management of endpoints, provider keys
//! and who may use them; `door` is where programs and the Playground call a model as the person. Usage, budgets and the trace list are
//! added beside them (`usage.rs`, `budgets.rs`, `api.rs`).

#![allow(clippy::doc_markdown)]

pub mod api;
pub mod budgets;
pub mod door;
pub mod endpoints;
pub mod usage;
