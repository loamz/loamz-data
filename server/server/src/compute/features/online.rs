//! The online store: one table, `loamz_features.online`, in a `PostgreSQL` database the customer owns, reached through a workspace connection.
//!
//! The materialize job writes it from the sandbox, through the runner's egress door. The server reads it here, with its own outbound
//! connection (the password comes from the vault by reference, at the connection's pinned version, and is never logged). It touches only
//! this schema and this table, keyed by view: keys and values, nothing else of that database. This is the one place that is `PostgreSQL`
//! only, because the database is the customer's, not ours.
//!
//! The host name is resolved once, the addresses are checked, and the connection goes to a checked address and no other (`hostaddr`), while
//! TLS still verifies the certificate against the name: a second DNS answer cannot get past the address rule.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use rustls_pki_types::{CertificateDer, pem::PemObject};
use serde_json::Value;
use tokio::{net::lookup_host, sync::Mutex, time::timeout};
use tokio_postgres::{
    Client, Config, NoTls,
    config::SslMode,
    error::SqlState,
    types::{ToSql, Type},
};
use tokio_postgres_rustls::MakeRustlsConnect;

use super::model::Stored;
use crate::{
    compute::connections::model::{ServerLink, server_may_reach},
    kernel::error::{Error, Result},
};

/// Made by the server before the first materialization, so the job only writes rows.
const DDL: &str = "CREATE SCHEMA IF NOT EXISTS loamz_features;
CREATE TABLE IF NOT EXISTS loamz_features.online (
    view_id TEXT NOT NULL, entity_key TEXT NOT NULL, vals TEXT NOT NULL, event_ms BIGINT NOT NULL, written_ms BIGINT NOT NULL,
    PRIMARY KEY (view_id, entity_key))";

const CONNECT: Duration = Duration::from_secs(5);
/// The most one statement may take: the database stops it, and this side gives up a little later if the network is silent.
const STATEMENT: Duration = Duration::from_secs(5);
const GIVE_UP: Duration = Duration::from_secs(7);

/// One connection per workspace connection (and its pinned secret version), which carries many reads at once, so a read does not pay for
/// TLS and a login each time. The lock is held only to look and to put, never while talking to a database.
type Clients = Mutex<HashMap<String, (String, Arc<Client>)>>;

fn clients() -> &'static Clients {
    static CLIENTS: OnceLock<Clients> = OnceLock::new();
    CLIENTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn unreachable(why: &str) -> Error {
    Error::Unavailable(format!("the online store is not reachable: {why}"))
}

/// What went wrong, with nothing in it from the database's own text beyond its error code.
fn failed(e: &tokio_postgres::Error) -> Error {
    match e.code() {
        Some(code) => unreachable(&format!("the database refused ({})", code.code())),
        None => unreachable("the connection failed (check the address, the password and TLS)"),
    }
}

/// The addresses to connect to, checked against the same rule as the runner's egress door.
async fn reach(link: &ServerLink) -> Result<Vec<SocketAddr>> {
    let addrs: Vec<SocketAddr> = match link.host.parse() {
        Ok(ip) => vec![SocketAddr::new(ip, link.port)],
        Err(_) => timeout(CONNECT, lookup_host((link.host.as_str(), link.port)))
            .await
            .map_err(|_| unreachable("the host name did not resolve in time"))?
            .map_err(|_| unreachable("the host name did not resolve"))?
            .collect(),
    };
    let allowed: Vec<SocketAddr> = addrs
        .into_iter()
        .filter(|a| server_may_reach(&link.host, a.ip(), &link.allowed_hosts))
        .collect();
    if allowed.is_empty() {
        return Err(unreachable(
            "the address is not one this server may connect to",
        ));
    }
    Ok(allowed)
}

/// How to connect: to `addr` and nowhere else, as `link.host` as far as TLS is concerned.
fn config(link: &ServerLink, addr: SocketAddr) -> Result<Config> {
    let mut c = Config::new();
    c.host(&link.host)
        .hostaddr(addr.ip())
        .port(addr.port())
        .user(&link.username)
        .password(&link.password)
        .connect_timeout(CONNECT)
        .application_name("loamz-features")
        .options(format!("-c statement_timeout={}", STATEMENT.as_millis()));
    if !link.database.is_empty() {
        c.dbname(&link.database);
    }
    if link.tls_mode == "disable" {
        // Plain text only to this machine itself.
        if !addr.ip().is_loopback() {
            return Err(unreachable("TLS is required away from this machine"));
        }
        c.ssl_mode(SslMode::Disable);
    } else {
        c.ssl_mode(SslMode::Require);
    }
    Ok(c)
}

/// The public roots, and the connection's own certificate authority when it has one. The certificate must be for the connection's host.
fn tls(ca_pem: &str) -> Result<MakeRustlsConnect> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if !ca_pem.trim().is_empty() {
        for item in CertificateDer::pem_slice_iter(ca_pem.as_bytes()) {
            let cert =
                item.map_err(|_| unreachable("the connection's certificate is not valid"))?;
            roots
                .add(cert)
                .map_err(|_| unreachable("the connection's certificate is not valid"))?;
        }
    }
    let config =
        rustls::ClientConfig::builder_with_provider(Arc::new(loamz_lake::objects::tls_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|_| unreachable("TLS could not be set up"))?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(MakeRustlsConnect::new(config))
}

/// Tries each checked address in turn.
async fn connect(link: &ServerLink) -> Result<Client> {
    let mut last = unreachable("the host name has no address");
    for addr in reach(link).await? {
        match connect_to(link, addr).await {
            Ok(client) => return Ok(client),
            Err(e) => last = e,
        }
    }
    Err(last)
}

async fn connect_to(link: &ServerLink, addr: SocketAddr) -> Result<Client> {
    let config = config(link, addr)?;
    // The connection is driven by a task of its own, which ends when the client is dropped or the database goes away.
    let opened = timeout(GIVE_UP, async {
        if link.tls_mode == "disable" {
            let (client, connection) = config.connect(NoTls).await.map_err(|e| failed(&e))?;
            tokio::spawn(connection);
            Ok(client)
        } else {
            let (client, connection) = config
                .connect(tls(&link.ca_pem)?)
                .await
                .map_err(|e| failed(&e))?;
            tokio::spawn(connection);
            Ok::<_, Error>(client)
        }
    })
    .await;
    opened.map_err(|_| unreachable("the connection timed out"))?
}

async fn client(link: &ServerLink) -> Result<Arc<Client>> {
    // Anything that changes where or as whom to connect makes a new connection.
    let version = format!(
        "{}:{}:{}:{}",
        link.version, link.updated_ms, link.host, link.port
    );
    if let Some((have, client)) = clients().lock().await.get(&link.id)
        && *have == version
        && !client.is_closed()
    {
        return Ok(Arc::clone(client));
    }
    let made = Arc::new(connect(link).await?);
    clients()
        .lock()
        .await
        .insert(link.id.clone(), (version, Arc::clone(&made)));
    Ok(made)
}

/// Waits for an answer, but not for ever: a silent network drops the kept connection so the next call makes a new one.
async fn answered<T>(
    link: &ServerLink,
    work: impl Future<Output = std::result::Result<T, tokio_postgres::Error>>,
) -> Result<std::result::Result<T, tokio_postgres::Error>> {
    if let Ok(answer) = timeout(GIVE_UP, work).await {
        Ok(answer)
    } else {
        clients().lock().await.remove(&link.id);
        Err(unreachable("it did not answer in time"))
    }
}

/// Makes the schema and table, if they are not there.
///
/// # Errors
/// The database cannot be reached, or refuses.
pub async fn prepare(link: &ServerLink) -> Result<()> {
    let client = client(link).await?;
    answered(link, client.batch_execute(DDL))
        .await?
        .map_err(|e| failed(&e))
}

/// Rows of a query, or none when nothing has been materialized yet and the table is not there.
async fn rows(
    link: &ServerLink,
    sql: &str,
    params: &[(&(dyn ToSql + Sync), Type)],
) -> Result<Vec<tokio_postgres::Row>> {
    let client = client(link).await?;
    match answered(link, client.query_typed(sql, params)).await? {
        Ok(rows) => Ok(rows),
        Err(e) if e.code() == Some(&SqlState::UNDEFINED_TABLE) => Ok(Vec::new()),
        Err(e) => Err(failed(&e)),
    }
}

/// The stored values of some entities of one view, by key.
///
/// # Errors
/// The database cannot be reached.
pub async fn read(
    link: &ServerLink,
    view: &str,
    keys: &[String],
) -> Result<HashMap<String, Stored>> {
    let found = rows(
        link,
        "SELECT entity_key, vals, event_ms FROM loamz_features.online WHERE view_id = $1 AND entity_key = ANY($2)",
        &[(&view, Type::TEXT), (&keys, Type::TEXT_ARRAY)],
    )
    .await?;
    let mut out = HashMap::with_capacity(found.len());
    for row in found {
        let key: String = row.try_get(0).map_err(|e| failed(&e))?;
        let vals: String = row.try_get(1).map_err(|e| failed(&e))?;
        let event_ms: i64 = row.try_get(2).map_err(|e| failed(&e))?;
        let Ok(Value::Object(values)) = serde_json::from_str::<Value>(&vals) else {
            continue;
        };
        out.insert(key, Stored { values, event_ms });
    }
    Ok(out)
}

/// How many entities of a view are stored and when the last one was written (None: nothing).
///
/// # Errors
/// The database cannot be reached.
pub async fn summary(link: &ServerLink, view: &str) -> Result<(i64, Option<i64>)> {
    let found = rows(
        link,
        "SELECT COUNT(*), MAX(written_ms) FROM loamz_features.online WHERE view_id = $1",
        &[(&view, Type::TEXT)],
    )
    .await?;
    let Some(row) = found.first() else {
        return Ok((0, None));
    };
    let count: i64 = row.try_get(0).map_err(|e| failed(&e))?;
    let written: Option<i64> = row.try_get(1).map_err(|e| failed(&e))?;
    Ok((count, written))
}

/// Removes every stored value of a view. Safe to run again.
///
/// # Errors
/// The database cannot be reached.
pub async fn purge(link: &ServerLink, view: &str) -> Result<()> {
    rows(
        link,
        "DELETE FROM loamz_features.online WHERE view_id = $1",
        &[(&view, Type::TEXT)],
    )
    .await
    .map(drop)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn link(host: &str, tls_mode: &str, allowed: &[&str]) -> ServerLink {
        ServerLink {
            id: "c".into(),
            version: 1,
            updated_ms: 0,
            kind: "postgres".into(),
            host: host.into(),
            port: 5432,
            database: "d".into(),
            username: "u".into(),
            password: "p".into(),
            tls_mode: tls_mode.into(),
            ca_pem: String::new(),
            allowed_hosts: allowed.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[tokio::test]
    async fn the_connection_goes_to_the_checked_address_and_private_ones_need_naming() {
        let addr = SocketAddr::from(([203, 0, 113, 9], 5432));
        let made = config(&link("db.example.com", "require", &[]), addr);
        let Ok(made) = made else {
            panic!("a public address with TLS is fine")
        };
        // The name is what TLS verifies; the address is where it connects, so the name is not looked up again.
        assert_eq!(made.get_hostaddrs(), [addr.ip()]);
        assert!(
            matches!(made.get_hosts(), [tokio_postgres::config::Host::Tcp(h)] if h == "db.example.com")
        );
        // Plain text away from this machine is refused.
        assert!(config(&link("db.example.com", "disable", &[]), addr).is_err());
        // A name that resolves to a private or loopback address is refused unless an admin named it.
        assert!(reach(&link("localhost", "require", &[])).await.is_err());
        assert!(
            reach(&link("localhost", "require", &["localhost"]))
                .await
                .is_ok()
        );
        assert!(
            reach(&link("169.254.169.254", "require", &["169.254.169.254"]))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn a_slow_connection_does_not_hold_the_clients_lock() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut slow = link("127.0.0.1", "disable", &["127.0.0.1"]);
        slow.id = "slow-connection-test".into();
        slow.port = listener.local_addr().unwrap().port();
        let attempt = tokio::spawn(async move { client(&slow).await });
        let (_socket, _) = timeout(Duration::from_secs(1), listener.accept())
            .await
            .unwrap()
            .unwrap();
        // The peer holds the connection open without completing the PostgreSQL handshake.
        let lock = timeout(Duration::from_millis(200), clients().lock()).await;
        assert!(lock.is_ok(), "a slow store must not block other stores");
        attempt.abort();
    }
}
