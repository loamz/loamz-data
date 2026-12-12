//! Connection and ingestion data models. Pure.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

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

/// The IPv4 address inside an IPv6 one: mapped (`::ffff:a.b.c.d`) or NAT64 (`64:ff9b::/96`, `64:ff9b:1::/48`).
fn embedded_v4(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    if let Some(mapped) = v6.to_ipv4_mapped() {
        return Some(mapped);
    }
    let seg = v6.segments();
    if seg[0] == 0x0064 && seg[1] == 0xff9b && (seg[2..6] == [0, 0, 0, 0] || seg[2] == 0x0001) {
        let [a, b] = seg[6].to_be_bytes();
        let [c, d] = seg[7].to_be_bytes();
        return Some(Ipv4Addr::new(a, b, c, d));
    }
    None
}

/// Addresses nobody may reach, even by name in `allowed_hosts`: link-local (cloud metadata), `0.0.0.0/8`, broadcast and multicast,
/// also when written inside an IPv6 address. The same rule as the runner's egress door.
#[must_use]
pub fn is_never_allowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.octets()[0] == 0 || v4.is_link_local() || v4.is_broadcast() || v4.is_multicast()
        }
        IpAddr::V6(v6) => match embedded_v4(v6) {
            Some(v4) => is_never_allowed_ip(IpAddr::V4(v4)),
            None => {
                v6.is_unspecified() || v6.is_multicast() || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        },
    }
}

/// Loopback, private, unique-local or CGNAT: reachable only when an admin listed the host in `allowed_hosts` (the same rule as the
/// runner's egress door, for the server's own outbound calls).
#[must_use]
pub fn is_private_or_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V6(v6) => match embedded_v4(v6) {
            Some(v4) => is_private_host_literal(&v4.to_string()),
            None => is_private_host_literal(&ip.to_string()),
        },
        IpAddr::V4(_) => is_private_host_literal(&ip.to_string()),
    }
}

/// Whether the server may open its own connection to `ip` (found for `host`): never the forbidden ones, and a private one only when named.
#[must_use]
pub fn server_may_reach(host: &str, ip: IpAddr, allowed_hosts: &[String]) -> bool {
    if is_never_allowed_ip(ip) {
        return false;
    }
    !is_private_or_loopback_ip(ip)
        || allowed_hosts.iter().any(|e| {
            let e = e.trim();
            !e.is_empty() && (e.eq_ignore_ascii_case(host) || e == ip.to_string())
        })
}

/// Everything the server needs to open its own connection to a connection's database. It has no `Debug`: the password never prints.
pub struct ServerLink {
    pub id: String,
    pub version: i64,
    pub updated_ms: i64,
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub database: String,
    pub username: String,
    pub password: String,
    pub tls_mode: String,
    pub ca_pem: String,
    pub allowed_hosts: Vec<String>,
}

/// Validates `ca_pem`: empty or contains a PEM CERTIFICATE block.
#[must_use]
pub fn valid_ca_pem(pem: &str) -> bool {
    let t = pem.trim();
    t.is_empty()
        || (t.contains("-----BEGIN CERTIFICATE-----") && t.contains("-----END CERTIFICATE-----"))
}

/// Full connection record returned to workspace admins (never contains the password).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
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
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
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
#[derive(Clone, Debug, Deserialize, Serialize, utoipa::ToSchema)]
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
    #[schema(write_only)]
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
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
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
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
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
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_reaches_private_addresses_only_by_name_and_metadata_never() {
        let reach = |ip: &str, allowed: &[&str]| {
            let allowed: Vec<String> = allowed.iter().map(|s| (*s).to_owned()).collect();
            ip.parse()
                .is_ok_and(|ip| server_may_reach("db", ip, &allowed))
        };
        assert!(reach("203.0.113.9", &[]));
        for private in [
            "127.0.0.1",
            "10.0.0.1",
            "100.64.0.1",
            "::1",
            "fd00::1",
            "64:ff9b::a00:1",
        ] {
            assert!(!reach(private, &[]), "{private}");
            assert!(reach(private, &["db"]), "{private}");
        }
        for never in [
            "169.254.169.254",
            "0.0.0.0",
            "::ffff:169.254.169.254",
            "64:ff9b::a9fe:a9fe",
            "fe80::1",
            "224.0.0.1",
        ] {
            assert!(!reach(never, &["db"]), "{never}");
        }
    }
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(untagged)]
#[allow(clippy::large_enum_variant)] // one value per reply, never stored in bulk
pub enum ListedConnection {
    Settings(Connection),
    Summary(ConnectionSummary),
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct ConnectionGrant {
    pub principal: String,
    pub privileges: Vec<String>,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct ConnectionGrants {
    pub items: Vec<ConnectionGrant>,
}
