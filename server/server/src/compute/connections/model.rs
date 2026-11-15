//! Connection and ingestion data models. Pure.

use serde::{Deserialize, Serialize};

/// Connection kinds supported for external databases and `SaaS`.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionKind {
    Postgres,
    Mysql,
    Http,
    S3,
    Sheets,
}

impl ConnectionKind {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::Mysql => "mysql",
            Self::Http => "http",
            Self::S3 => "s3",
            Self::Sheets => "sheets",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "postgres" => Some(Self::Postgres),
            "mysql" => Some(Self::Mysql),
            "http" => Some(Self::Http),
            "s3" => Some(Self::S3),
            "sheets" => Some(Self::Sheets),
            _ => None,
        }
    }
}

/// A stored connection record without secret values.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Connection {
    pub name: String,
    pub kind: String,
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub database: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub username: String,
    /// Vault reference path (e.g. `loamz-data/conn#<name>`), NEVER the secret value.
    pub secret: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_hosts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tested_ms: Option<i64>,
    pub status: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_by: Vec<String>,
    pub created_ms: i64,
}

/// Internal database row for a connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionRow {
    pub workspace_id: String,
    pub org_id: String,
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: Option<i64>,
    pub database: String,
    pub username: String,
    pub secret_path: String,
    pub secret_version: i64,
    pub allowed_hosts: String,
    pub last_tested_ms: Option<i64>,
    pub status: String,
    pub created_by: String,
    pub created_ms: i64,
    pub updated_ms: i64,
}

/// Parameters for creating or updating a connection.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SaveConnectionRequest {
    pub name: String,
    pub kind: String,
    pub host: String,
    #[serde(default)]
    pub port: Option<i64>,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    /// Secret material (password, token, or json) sent by client on write.
    pub secret: serde_json::Value,
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
}

/// Result of testing a connection.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConnectionTestResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<serde_json::Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}

/// Ingest source specification.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct IngestSource {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
}

/// Ingest request to import data from a connection into an Iceberg table.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct IngestRequest {
    pub connection: String,
    pub source: IngestSource,
    pub target: String,
    #[serde(default = "default_ingest_mode")]
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_compute: Option<String>,
}

fn default_ingest_mode() -> String {
    "create".into()
}

/// Validates a connection name: lowercase ascii letters, numbers, underscores, starting with letter, max 64.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Validates an ingest request.
///
/// # Errors
/// If the request fails name, mode, source, or target format checks.
pub fn validate_ingest(req: &IngestRequest) -> Result<(), &'static str> {
    if !valid_name(&req.connection) {
        return Err("connection name is invalid");
    }
    if !matches!(req.mode.as_str(), "create" | "append" | "replace" | "merge") {
        return Err("mode must be create, append, replace or merge");
    }
    if req.source.tables.is_empty() && req.source.query.is_none() && req.source.endpoint.is_none() {
        return Err("source must specify tables, query or endpoint");
    }
    let parts: Vec<&str> = req.target.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty()) {
        return Err("target must be catalog.schema.table");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_names_validity() {
        assert!(valid_name("prod_pg"));
        assert!(valid_name("db1"));
        assert!(!valid_name("Prod_pg"));
        assert!(!valid_name("1db"));
        assert!(!valid_name("db-prod"));
    }

    #[test]
    fn ingest_validation() {
        let req = IngestRequest {
            connection: "prod_pg".into(),
            source: IngestSource {
                tables: vec!["orders".into()],
                query: None,
                endpoint: None,
            },
            target: "etl.main.orders".into(),
            mode: "create".into(),
            key: None,
            target_compute: None,
        };
        assert!(validate_ingest(&req).is_ok());

        let mut bad = req.clone();
        bad.mode = "invalid".into();
        assert!(validate_ingest(&bad).is_err());
    }
}
