//! Governed sources, durable indexing and grant-filtered retrieval.

#![allow(
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::float_cmp,
    clippy::type_complexity,
    clippy::doc_markdown
)]

pub mod api;
pub mod embedder;
pub mod extractor;
pub mod model;
pub mod service;
mod store;
