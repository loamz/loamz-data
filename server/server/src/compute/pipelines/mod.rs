//! Pipelines: several steps with dependencies, run by Airflow (proposal 0014). A pipeline is a catalog object; its steps are data, and each one
//! becomes one Loamz run, made by this server as the pipeline's owner when Airflow asks.

pub mod api;
pub mod model;
pub mod overview;
pub mod quality;
pub mod service;
pub mod store;
pub mod token;
