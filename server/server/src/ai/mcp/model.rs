//! The built-in MCP tool inputs and their catalogue descriptions.

use serde::Deserialize;
use serde_json::{Value, json};

pub const ROW_LIMIT: i64 = 200;
pub const CATALOG_LIMIT: usize = 100;

pub const CATALOG: &str = "list_catalog";
pub const SQL: &str = "sql_query";
pub const KNOWLEDGE: &str = "knowledge_search";
pub const PIPELINE: &str = "run_pipeline";

pub fn descriptor(name: &str) -> Option<(&'static str, Value)> {
    let (description, properties, required) = match name {
        CATALOG => (
            "List catalog names you may browse. Pass a parent ID to list its children.",
            json!({"parent_id":{"type":"string"}}),
            json!([]),
        ),
        SQL => (
            "Run one governed SQL query. Results contain at most 200 rows.",
            json!({"sql":{"type":"string"}, "limit":{"type":"integer","minimum":1,"maximum":ROW_LIMIT}}),
            json!(["sql"]),
        ),
        KNOWLEDGE => (
            "Search a knowledge base using your current source access.",
            json!({"id":{"type":"string"}, "query":{"type":"string"}, "k":{"type":"integer","minimum":1,"maximum":100}}),
            json!(["id", "query"]),
        ),
        PIPELINE => (
            "Trigger a pipeline you can execute.",
            json!({"id":{"type":"string"}}),
            json!(["id"]),
        ),
        _ => return None,
    };
    Some((
        description,
        json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogInput {
    #[serde(default)]
    pub parent_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SqlInput {
    pub sql: String,
    pub limit: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnowledgeInput {
    pub id: String,
    pub query: String,
    pub k: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipelineInput {
    pub id: String,
}
