//! Connection and ingestion data models. Pure.

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

/// Connection kinds supported for external databases.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionKind {
    Postgres,
}

impl ConnectionKind {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Postgres => "postgres",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "postgres" => Some(Self::Postgres),
            _ => None,
        }
    }

    #[must_use]
    pub fn default_port(&self) -> u16 {
        match self {
            Self::Postgres => 5432,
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

/// Whether `host` is a literal private/loopback address (where `tls_mode = "disable"` may be permitted by an admin).
#[must_use]
pub fn is_private_host_literal(host: &str) -> bool {
    let h = host.trim();
    if h.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match h.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            let o = v4.octets();
            v4.is_loopback() || v4.is_private() || (o[0] == 100 && (o[1] & 0xc0) == 64)
        }
        Ok(IpAddr::V6(v6)) => {
            if let Some(m) = v6.to_ipv4_mapped() {
                let o = m.octets();
                return m.is_loopback() || m.is_private() || (o[0] == 100 && (o[1] & 0xc0) == 64);
            }
            v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00
        }
        Err(_) => false,
    }
}

/// Validates `ca_pem`: empty or contains a PEM CERTIFICATE block.
#[must_use]
pub fn valid_ca_pem(pem: &str) -> bool {
    let t = pem.trim();
    t.is_empty()
        || (t.contains("-----BEGIN CERTIFICATE-----") && t.contains("-----END CERTIFICATE-----"))
}

/// Full connection record returned to workspace admins (never contains the password).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Connection {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub database: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub username: String,
    pub tls_mode: String,
    #[serde(default)]
    pub has_ca: bool,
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

/// Minimal connection summary returned to non-admin workspace members with `USE_CONNECTION`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConnectionSummary {
    pub name: String,
    pub kind: String,
}

/// Internal database row for a connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionRow {
    pub id: String,
    pub workspace_id: String,
    pub org_id: String,
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: Option<i64>,
    pub database: String,
    pub username: String,
    pub tls_mode: String,
    pub ca_pem: String,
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
            id: self.id.clone(),
            name: self.name.clone(),
            kind: self.kind.clone(),
            host: self.host.clone(),
            port: self.port,
            database: self.database.clone(),
            username: self.username.clone(),
            tls_mode: self.tls_mode.clone(),
            has_ca: !self.ca_pem.trim().is_empty(),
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
    /// Password written to `OpenBao` (`connections/<ws>/<name>#password`); required on create, optional on update.
    #[serde(default)]
    pub password: Option<String>,
    /// `"require"` (default, verify TLS upstream) or `"disable"` (only allowed for private/loopback addresses).
    #[serde(default)]
    pub tls_mode: Option<String>,
    /// Optional PEM-encoded CA certificate to verify upstream TLS.
    #[serde(default)]
    pub ca_pem: Option<String>,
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
    pub tls_mode: String,
    #[serde(default)]
    pub ca_pem: String,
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
