//! The server's integration tests, in one test binary. Each file here used to be a binary of its own, and linking a dozen of them
//! (each with the whole server inside) cost more than running them. Run one subject with `cargo test --test it -- mlflow::`.

mod common;

mod adversarial;
mod alerts;
mod api;
mod compute;
mod compute_choice;
mod connections;
mod erase;
mod events;
mod features;
mod functions;
mod gateway;
mod ide;
mod isolation;
mod knowledge;
mod limits;
mod lineage;
mod mcp;
mod mlflow;
mod mlflow_models;
mod mlflow_native;
mod mlflow_registries;
mod narrowing;
mod pipelines;
mod pipelines_overview;
mod quality;
mod roles;
mod schedules;
mod serving;
mod system_tables;
mod token;
mod webdav;
