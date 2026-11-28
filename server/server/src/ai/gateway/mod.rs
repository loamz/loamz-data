//! The AI gateway (proposal 0015): models through MLflow's gateway, governed by Loamz. `endpoints` is the management of endpoints, provider keys
//! and who may use them; `door` is where programs call a model as the person, and `playground` is how MLflow's own Playground (framed in the console) reaches it. Usage, budgets and the trace list are
//! added beside them (`usage.rs`, `budgets.rs`, `api.rs`); `call` is where the server itself calls a model as a person (indexing, search).

#![allow(clippy::doc_markdown)]

pub mod api;
pub mod budgets;
pub mod call;
pub mod door;
pub mod endpoints;
pub mod playground;
pub mod usage;
