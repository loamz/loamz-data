//! The feature store (proposal 0017): feature views as catalog objects, point-in-time joins and an online store, run with Feast in the sandbox.

pub mod api;
pub mod model;
mod online;
pub mod service;
mod store;
