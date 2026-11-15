//! The server's integration tests, in one test binary. Each file here used to be a binary of its own, and linking a dozen of them
//! (each with the whole server inside) cost more than running them. Run one subject with `cargo test --test it -- mlflow::`.

mod common;

mod adversarial;
mod alerts;
mod api;
mod compute;
mod connections;
mod erase;
mod functions;
mod gateway;
mod ide;
mod kernels;
mod knowledge;
mod limits;
mod lineage;
mod mlflow;
mod mlflow_native;
mod pipelines;
mod pipelines_overview;
mod quality;
mod schedules;
mod token;
mod webdav;
mod work;
