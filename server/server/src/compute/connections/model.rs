//! Connection and ingestion data models. Pure.

use serde::{Deserialize, Serialize};

/// Connection kinds supported for external databases.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionKind {
    Postgres,
    Mysql,
}

impl ConnectionKind {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
            Self::Mysql => "mysql",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "postgres" => Some(Self::Postgres),
            "mysql" => Some(Self::Mysql),
            _ => None,
        }
    }

    #[must_use]
    pub fn default_port(&self) -> u16 {
        match self {
            Self::Postgres => 5432,
            Self::Mysql => 3306,
        }
    }
}

/// Validates a connection name: lower-case ASCII letters, digits, `_`, `-`, starting with a letter, 1..=64 chars.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// Validates a host string (non-empty, no whitespace/control chars/slashes/userinfo).
#[must_use]
pub fn valid_host(host: &str) -> bool {
    let h = host.trim();
    !h.is_empty()
        && h.len() <= 253
        && !h.contains('/')
        && !h.contains('@')
        && h.chars().all(|c| !c.is_whitespace() && !c.is_control())
}

/// Validates an optional port (1..=65535).
#[must_use]
pub fn valid_port(port: Option<i64>) -> bool {
    match port {
        None => true,
        Some(p) => (1..=65535).contains(&p),
    }
}

/// Full connection record returned to workspace admins (never contains the password).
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
    /// Vault reference (`connections/<ws>/<name>#password`), NEVER the password value.
    pub secret: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_hosts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tested_ms: Option<i64>,
    pub status: String,
    pub created_ms: i64,
    pub updated_ms: i64,
}

/// Minimal connection summary returned to non-admin workspace members.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConnectionSummary {
    pub name: String,
    pub kind: String,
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

impl ConnectionRow {
    #[must_use]
    pub fn to_view(&self) -> Connection {
        let allowed_hosts: Vec<String> =
            serde_json::from_str(&self.allowed_hosts).unwrap_or_default();
        Connection {
            name: self.name.clone(),
            kind: self.kind.clone(),
            host: self.host.clone(),
            port: self.port,
            database: self.database.clone(),
            username: self.username.clone(),
            secret: format!("{}#password", self.secret_path),
            allowed_hosts,
            last_tested_ms: self.last_tested_ms,
            status: self.status.clone(),
            created_ms: self.created_ms,
            updated_ms: self.updated_ms,
        }
    }

    #[must_use]
    pub fn to_summary(&self) -> ConnectionSummary {
        ConnectionSummary {
            name: self.name.clone(),
            kind: self.kind.clone(),
        }
    }
}

/// Request to create or update a connection.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SaveConnectionRequest {
    #[serde(default)]
    pub name: String,
    pub kind: String,
    pub host: String,
    #[serde(default)]
    pub port: Option<i64>,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    /// Password written to OpenBao (`connections/<ws>/<name>#password`); required on create, optional on update.
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
}

/// Result of testing a connection through the egress door.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConnectionTestResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
}

/// Grant handed to the runner in a lease (never forwarded into the sandbox).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct EgressGrant {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub kind: String,
    #[serde(default)]
    pub database: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
}

/// Ingest source specification.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct IngestSource {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
}

fn default_ingest_mode() -> String {
    "replace".into()
}

/// Request to ingest data from a connection into an Iceberg table.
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
