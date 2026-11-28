//! Runner egress door: one Unix socket per declared `PostgreSQL` connection, no password in the sandbox.
//!
//! Each connection in a run's lease gets a Unix domain socket at `<dir>/<name>.sock`. The proxy
//! resolves the host once at connect time, unconditionally refuses link-local (`169.254.0.0/16`,
//! `fe80::/10`), `0.0.0.0/8`, unspecified, multicast, and their `::ffff:` / NAT64 forms, refuses
//! loopback/private/CGNAT ranges unless explicitly listed by an admin in `allowed_hosts`, enforces
//! connect timeout, per-run open-socket cap, and per-run byte cap, speaks TLS upstream (`rustls`,
//! with optional custom CA) unless `tls_mode == "disable"` on a private address, and performs
//! Postgres authentication (`AuthenticationOk`, `Cleartext` over TLS only, `SCRAM-SHA-256` with
//! random nonce and server `v=` verification) so the password never enters the sandbox.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use hmac::{Hmac, Mac};
use rand::{RngCore, rngs::OsRng};
use rustls_pki_types::{CertificateDer, ServerName, pem::PemObject};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf},
    net::{TcpStream, UnixListener, UnixStream, lookup_host},
    sync::{Notify, Semaphore},
    task::JoinHandle,
    time::timeout,
};
use tokio_rustls::{TlsConnector, client::TlsStream};
use tracing::warn;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OPEN_SOCKETS: usize = 64;
const MAX_BYTES_PER_RUN: u64 = 256 * 1024 * 1024;
const MAX_STARTUP_BYTES: usize = 64 * 1024;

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
    #[serde(default = "default_tls_mode")]
    pub tls_mode: String,
    #[serde(default)]
    pub ca_pem: String,
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
}

fn default_tls_mode() -> String {
    "require".into()
}

/// Validates a connection name for use as a Unix socket filename.
#[must_use]
pub fn valid_socket_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn extract_embedded_v4(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    if let Some(m) = v6.to_ipv4_mapped() {
        return Some(m);
    }
    let seg = v6.segments();
    // NAT64 well-known prefix 64:ff9b::/96 or local-use 64:ff9b:1::/48
    if seg[0] == 0x0064 && seg[1] == 0xff9b && (seg[2..6] == [0, 0, 0, 0] || seg[2] == 0x0001) {
        let hi = seg[6].to_be_bytes();
        let lo = seg[7].to_be_bytes();
        return Some(Ipv4Addr::new(hi[0], hi[1], lo[0], lo[1]));
    }
    None
}

fn is_never_allowed_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    o[0] == 0 // 0.0.0.0/8
        || v4.is_link_local() // 169.254.0.0/16 (cloud metadata)
        || v4.is_broadcast()
        || v4.is_multicast()
}

/// Returns true when `ip` is NEVER allowed, even if listed in `allowed_hosts`
/// (link-local / cloud metadata, `0.0.0.0/8`, unspecified, multicast, including `::ffff:` and NAT64).
#[must_use]
pub fn is_never_allowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_never_allowed_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = extract_embedded_v4(v6) {
                return is_never_allowed_v4(v4);
            }
            let seg = v6.segments();
            v6.is_unspecified() || v6.is_multicast() || (seg[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
        }
    }
}

fn is_private_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback() || v4.is_private() || (o[0] == 100 && (o[1] & 0xc0) == 64) // CGNAT 100.64.0.0/10
}

/// Returns true when `ip` is loopback, private, unique-local, or CGNAT (allowed only if in `allowed_hosts`).
#[must_use]
pub fn is_private_or_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = extract_embedded_v4(v6) {
                return is_private_v4(v4);
            }
            v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00
        }
    }
}

/// Returns true if an admin explicitly listed `host` or `ip` in `allowed_hosts`.
#[must_use]
pub fn is_allowed_host(host: &str, ip: IpAddr, allowed_hosts: &[String]) -> bool {
    if is_never_allowed_ip(ip) {
        return false;
    }
    let ip_str = ip.to_string();
    allowed_hosts.iter().any(|entry| {
        let e = entry.trim();
        !e.is_empty() && (e.eq_ignore_ascii_case(host) || e == ip_str)
    })
}

/// Resolves `host:port` once and returns the first permitted `SocketAddr`.
pub async fn resolve_and_check(
    host: &str,
    port: u16,
    allowed_hosts: &[String],
) -> Result<SocketAddr, String> {
    let check = |ip: IpAddr| -> bool {
        !is_never_allowed_ip(ip)
            && (!is_private_or_loopback_ip(ip) || is_allowed_host(host, ip, allowed_hosts))
    };
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !check(ip) {
            return Err(format!("refused egress address {ip}"));
        }
        return Ok(SocketAddr::new(ip, port));
    }
    let addrs: Vec<SocketAddr> = lookup_host((host, port))
        .await
        .map_err(|e| format!("dns lookup failed for {host}: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("dns lookup returned no addresses for {host}"));
    }
    for addr in addrs {
        if check(addr.ip()) {
            return Ok(addr);
        }
    }
    Err(format!(
        "refused non-public or blocked address resolved for {host}"
    ))
}

pub struct EgressDoors {
    tasks: Vec<JoinHandle<()>>,
    sockets: Vec<PathBuf>,
    shutdown: Arc<Notify>,
}

impl EgressDoors {
    pub fn start(dir: &Path, grants: &[EgressGrant]) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut tasks = Vec::new();
        let mut sockets = Vec::new();
        let shutdown = Arc::new(Notify::new());
        let permits = Arc::new(Semaphore::new(MAX_OPEN_SOCKETS));
        let bytes_used = Arc::new(AtomicU64::new(0));

        for grant in grants {
            if !valid_socket_name(&grant.name) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("invalid egress socket name: {}", grant.name),
                ));
            }
            let socket_path = dir.join(format!("{}.sock", grant.name));
            if socket_path.exists() {
                let _ = std::fs::remove_file(&socket_path);
            }
            let listener = UnixListener::bind(&socket_path)?;
            sockets.push(socket_path);

            let grant = grant.clone();
            let permits = permits.clone();
            let bytes_used = bytes_used.clone();
            let stop = shutdown.clone();
            let task = tokio::spawn(async move {
                loop {
                    tokio::select! {
                        () = stop.notified() => break,
                        accepted = listener.accept() => {
                            let Ok((client, _)) = accepted else { break };
                            let Ok(permit) = permits.clone().try_acquire_owned() else {
                                warn!(egress = %grant.name, "egress door: max open sockets reached");
                                continue;
                            };
                            let g = grant.clone();
                            let bytes = bytes_used.clone();
                            let conn_stop = stop.clone();
                            tokio::spawn(async move {
                                let _permit = permit;
                                tokio::select! {
                                    () = conn_stop.notified() => {}
                                    res = handle_client(client, &g, &bytes) => {
                                        if let Err(e) = res {
                                            warn!(egress = %g.name, error = %e, "egress connection ended");
                                        }
                                    }
                                }
                            });
                        }
                    }
                }
            });
            tasks.push(task);
        }

        Ok(Self {
            tasks,
            sockets,
            shutdown,
        })
    }

    pub async fn close(self) {
        self.shutdown.notify_waiters();
        for t in self.tasks {
            t.abort();
        }
        for s in self.sockets {
            let _ = tokio::fs::remove_file(s).await;
        }
    }
}

enum Upstream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for Upstream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match &mut *self {
            Self::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Self::Tls(s) => Pin::new(&mut **s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Upstream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match &mut *self {
            Self::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Self::Tls(s) => Pin::new(&mut **s).poll_write(cx, buf),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match &mut *self {
            Self::Plain(s) => Pin::new(s).poll_flush(cx),
            Self::Tls(s) => Pin::new(&mut **s).poll_flush(cx),
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match &mut *self {
            Self::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Self::Tls(s) => Pin::new(&mut **s).poll_shutdown(cx),
        }
    }
}

async fn connect_upstream_tls(
    mut tcp: TcpStream,
    host: &str,
    ca_pem: &str,
) -> Result<Upstream, String> {
    // Postgres SSLRequest: len=8, code=80877103
    tcp.write_all(&[0, 0, 0, 8, 4, 210, 22, 47])
        .await
        .map_err(|e| format!("pg ssl request write: {e}"))?;
    let mut reply = [0u8; 1];
    tcp.read_exact(&mut reply)
        .await
        .map_err(|e| format!("pg ssl request reply: {e}"))?;
    if reply[0] != b'S' {
        return Err("upstream postgres refused TLS".into());
    }

    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if !ca_pem.trim().is_empty() {
        for item in CertificateDer::pem_slice_iter(ca_pem.as_bytes()) {
            let cert = item.map_err(|e| format!("invalid ca_pem certificate: {e}"))?;
            roots
                .add(cert)
                .map_err(|e| format!("could not add ca_pem certificate: {e}"))?;
        }
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| format!("rustls config error: {e}"))?
    .with_root_certificates(roots)
    .with_no_client_auth();

    let server_name = ServerName::try_from(host.to_owned())
        .map_err(|e| format!("invalid TLS server name `{host}`: {e}"))?;
    let tls = TlsConnector::from(Arc::new(config))
        .connect(server_name, tcp)
        .await
        .map_err(|e| format!("TLS handshake failed for `{host}`: {e}"))?;
    Ok(Upstream::Tls(Box::new(tls)))
}

async fn handle_client(
    mut client: UnixStream,
    grant: &EgressGrant,
    bytes_used: &AtomicU64,
) -> Result<(), String> {
    if grant.kind != "postgres" {
        return Err(format!("unsupported egress kind {}", grant.kind));
    }
    let addr = resolve_and_check(&grant.host, grant.port, &grant.allowed_hosts).await?;
    let tcp = timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
        .await
        .map_err(|_| format!("connect timeout to {addr}"))?
        .map_err(|e| format!("connect failed to {addr}: {e}"))?;

    let use_tls = if grant.tls_mode == "disable" {
        if !is_private_or_loopback_ip(addr.ip()) {
            return Err("refused plaintext egress to non-private address".into());
        }
        false
    } else {
        true
    };

    let mut upstream = if use_tls {
        connect_upstream_tls(tcp, &grant.host, &grant.ca_pem).await?
    } else {
        Upstream::Plain(tcp)
    };

    if !grant.password.is_empty() {
        pg_authenticate(&mut client, &mut upstream, grant, use_tls).await?;
    }

    Box::pin(copy_with_limit(client, upstream, bytes_used)).await
}

async fn copy_with_limit(
    mut client: UnixStream,
    mut upstream: Upstream,
    bytes_used: &AtomicU64,
) -> Result<(), String> {
    let (mut cr, mut cw) = client.split();
    let (mut ur, mut uw) = tokio::io::split(&mut upstream);
    let a = async {
        let mut buf = [0u8; 16384];
        loop {
            let n = cr.read(&mut buf).await.map_err(|e| e.to_string())?;
            if n == 0 {
                let _ = uw.shutdown().await;
                return Ok::<_, String>(());
            }
            if bytes_used.fetch_add(n as u64, Ordering::Relaxed) + (n as u64) > MAX_BYTES_PER_RUN {
                return Err("egress byte limit exceeded".into());
            }
            uw.write_all(&buf[..n]).await.map_err(|e| e.to_string())?;
        }
    };
    let b = async {
        let mut buf = [0u8; 16384];
        loop {
            let n = ur.read(&mut buf).await.map_err(|e| e.to_string())?;
            if n == 0 {
                let _ = cw.shutdown().await;
                return Ok::<_, String>(());
            }
            if bytes_used.fetch_add(n as u64, Ordering::Relaxed) + (n as u64) > MAX_BYTES_PER_RUN {
                return Err("egress byte limit exceeded".into());
            }
            cw.write_all(&buf[..n]).await.map_err(|e| e.to_string())?;
        }
    };
    tokio::try_join!(a, b)?;
    Ok(())
}

/// Speaks Postgres Startup + Authentication (`Ok`, `Cleartext` over TLS only, `SCRAM-SHA-256`) with
/// upstream using `grant.username` and `grant.password`, returning `AuthenticationOk` to the sandbox.
async fn pg_authenticate(
    client: &mut UnixStream,
    upstream: &mut Upstream,
    grant: &EgressGrant,
    is_tls: bool,
) -> Result<(), String> {
    let mut len_buf = [0u8; 4];
    client
        .read_exact(&mut len_buf)
        .await
        .map_err(|e| format!("pg startup read: {e}"))?;
    let mut msg_len = u32::from_be_bytes(len_buf) as usize;
    if !(8..=MAX_STARTUP_BYTES).contains(&msg_len) {
        return Err("invalid pg startup packet length".into());
    }
    let mut body = vec![0u8; msg_len - 4];
    client
        .read_exact(&mut body)
        .await
        .map_err(|e| format!("pg startup body: {e}"))?;

    if msg_len == 8 && u32::from_be_bytes([body[0], body[1], body[2], body[3]]) == 80_877_103 {
        client
            .write_all(b"N")
            .await
            .map_err(|e| format!("pg ssl reply: {e}"))?;
        client
            .read_exact(&mut len_buf)
            .await
            .map_err(|e| format!("pg startup read: {e}"))?;
        msg_len = u32::from_be_bytes(len_buf) as usize;
        if !(8..=MAX_STARTUP_BYTES).contains(&msg_len) {
            return Err("invalid pg startup packet length".into());
        }
        body = vec![0u8; msg_len - 4];
        client
            .read_exact(&mut body)
            .await
            .map_err(|e| format!("pg startup body: {e}"))?;
    }

    let startup = rewrite_pg_startup(&body, grant);
    upstream
        .write_all(&startup)
        .await
        .map_err(|e| format!("pg upstream startup write: {e}"))?;

    let mut expected_server_sig: Option<Vec<u8>> = None;
    loop {
        let (tag, payload) = read_pg_msg(upstream).await?;
        if tag != b'R' || payload.len() < 4 {
            send_pg_msg(client, tag, &payload).await?;
            if tag == b'Z' || tag == b'E' {
                return Ok(());
            }
            continue;
        }
        let code = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
        match code {
            0 => {
                if expected_server_sig.is_some() {
                    return Err("scram server skipped AuthenticationSASLFinal".into());
                }
                send_pg_msg(client, b'R', &0u32.to_be_bytes()).await?;
                return Ok(());
            }
            3 => {
                if !is_tls {
                    return Err("refused cleartext password without TLS".into());
                }
                let mut pw = grant.password.as_bytes().to_vec();
                pw.push(0);
                send_pg_msg(upstream, b'p', &pw).await?;
            }
            10 => {
                let sig = scram_sha256(upstream, &grant.username, &grant.password).await?;
                expected_server_sig = Some(sig);
            }
            12 => {
                let expected = expected_server_sig
                    .take()
                    .ok_or_else(|| "unexpected AuthenticationSASLFinal".to_owned())?;
                let server_final = String::from_utf8_lossy(&payload[4..]);
                let got_b64 = server_final
                    .split(',')
                    .find_map(|p| p.strip_prefix("v="))
                    .ok_or_else(|| "scram server final missing v=".to_owned())?;
                let got = b64_decode(got_b64)?;
                if !constant_time_eq(&got, &expected) {
                    return Err("scram server signature mismatch".into());
                }
            }
            other => {
                return Err(format!("unsupported postgres auth method {other}"));
            }
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn rewrite_pg_startup(body: &[u8], grant: &EgressGrant) -> Vec<u8> {
    let proto = &body[..4];
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut parts = body[4..].split(|&b| b == 0).filter(|s| !s.is_empty());
    while let (Some(k), Some(v)) = (parts.next(), parts.next()) {
        let key = String::from_utf8_lossy(k).into_owned();
        let val = String::from_utf8_lossy(v).into_owned();
        if (key == "user" && !grant.username.is_empty())
            || (key == "database" && !grant.database.is_empty())
        {
            continue;
        }
        pairs.push((key, val));
    }
    if !grant.username.is_empty() {
        pairs.push(("user".into(), grant.username.clone()));
    }
    if !grant.database.is_empty() {
        pairs.push(("database".into(), grant.database.clone()));
    }
    let mut out_body = proto.to_vec();
    for (k, v) in pairs {
        out_body.extend_from_slice(k.as_bytes());
        out_body.push(0);
        out_body.extend_from_slice(v.as_bytes());
        out_body.push(0);
    }
    out_body.push(0);
    let total = u32::try_from(out_body.len() + 4).unwrap_or(8);
    let mut packet = total.to_be_bytes().to_vec();
    packet.extend_from_slice(&out_body);
    packet
}

async fn read_pg_msg<S: AsyncReadExt + Unpin>(s: &mut S) -> Result<(u8, Vec<u8>), String> {
    let mut hdr = [0u8; 5];
    s.read_exact(&mut hdr)
        .await
        .map_err(|e| format!("pg read header: {e}"))?;
    let len = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
    if !(4..=16 * 1024 * 1024).contains(&len) {
        return Err("invalid pg message length".into());
    }
    let mut payload = vec![0u8; len - 4];
    s.read_exact(&mut payload)
        .await
        .map_err(|e| format!("pg read payload: {e}"))?;
    Ok((hdr[0], payload))
}

async fn send_pg_msg<S: AsyncWriteExt + Unpin>(
    s: &mut S,
    tag: u8,
    payload: &[u8],
) -> Result<(), String> {
    let len = u32::try_from(payload.len() + 4).map_err(|_| "pg message too large".to_owned())?;
    let mut buf = Vec::with_capacity(5 + payload.len());
    buf.push(tag);
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(payload);
    s.write_all(&buf)
        .await
        .map_err(|e| format!("pg write: {e}"))
}

/// Performs SCRAM-SHA-256 with a CSPRNG client nonce and returns the expected `ServerSignature` for `v=` verification.
async fn scram_sha256(
    upstream: &mut Upstream,
    username: &str,
    password: &str,
) -> Result<Vec<u8>, String> {
    let mut nonce_bytes = [0u8; 18];
    OsRng.fill_bytes(&mut nonce_bytes);
    let c_nonce = b64_encode(&nonce_bytes);
    let bare = format!(
        "n={},r={c_nonce}",
        username.replace('=', "=3D").replace(',', "=2C")
    );
    let client_first = format!("n,,{bare}");
    let mut init_payload = b"SCRAM-SHA-256\0".to_vec();
    let cf_len = i32::try_from(client_first.len()).unwrap_or(0);
    init_payload.extend_from_slice(&cf_len.to_be_bytes());
    init_payload.extend_from_slice(client_first.as_bytes());
    send_pg_msg(upstream, b'p', &init_payload).await?;

    let (tag, payload) = read_pg_msg(upstream).await?;
    if tag != b'R'
        || payload.len() < 4
        || u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]) != 11
    {
        return Err("expected SCRAM server-first-message".into());
    }
    let server_first = String::from_utf8_lossy(&payload[4..]).into_owned();
    let mut s_nonce = "";
    let mut salt_b64 = "";
    let mut iter: u32 = 4096;
    for part in server_first.split(',') {
        if let Some(v) = part.strip_prefix("r=") {
            s_nonce = v;
        } else if let Some(v) = part.strip_prefix("s=") {
            salt_b64 = v;
        } else if let Some(v) = part.strip_prefix("i=") {
            iter = v.parse().map_err(|_| "invalid scram iterations")?;
        }
    }
    if !s_nonce.starts_with(&c_nonce) || s_nonce.len() <= c_nonce.len() {
        return Err("scram server nonce mismatch".into());
    }
    let salt = b64_decode(salt_b64)?;
    let salted = pbkdf2_hmac_sha256(password.as_bytes(), &salt, iter);
    let client_key = hmac_sha256(&salted, b"Client Key");
    let server_key = hmac_sha256(&salted, b"Server Key");
    let stored_key = Sha256::digest(client_key);
    let final_no_proof = format!("c=biws,r={s_nonce}");
    let auth_message = format!("{bare},{server_first},{final_no_proof}");
    let client_sig = hmac_sha256(&stored_key, auth_message.as_bytes());
    let server_sig = hmac_sha256(&server_key, auth_message.as_bytes());
    let proof: Vec<u8> = client_key
        .iter()
        .zip(client_sig.iter())
        .map(|(a, b)| a ^ b)
        .collect();
    let client_final = format!("{final_no_proof},p={}", b64_encode(&proof));
    send_pg_msg(upstream, b'p', client_final.as_bytes()).await?;
    Ok(server_sig.to_vec())
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(key) else {
        unreachable!("hmac accepts any key length");
    };
    mac.update(data);
    mac.finalize().into_bytes().into()
}

fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut block = Vec::with_capacity(salt.len() + 4);
    block.extend_from_slice(salt);
    block.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha256(password, &block);
    let mut out = u;
    for _ in 1..iterations {
        u = hmac_sha256(password, &u);
        for (o, b) in out.iter_mut().zip(u.iter()) {
            *o ^= b;
        }
    }
    out
}

fn b64_encode(input: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for c in input.chunks(3) {
        let b0 = u32::from(c[0]);
        let b1 = u32::from(*c.get(1).unwrap_or(&0));
        let b2 = u32::from(*c.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if c.len() > 1 {
            T[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let val = |b: u8| -> Result<u8, String> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("invalid base64".into()),
        }
    };
    let bytes = s.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err("invalid base64 length".into());
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for c in bytes.chunks_exact(4) {
        let a = val(c[0])?;
        let b = val(c[1])?;
        let d2 = if c[2] == b'=' { None } else { Some(val(c[2])?) };
        let d3 = if c[3] == b'=' { None } else { Some(val(c[3])?) };
        out.push((a << 2) | (b >> 4));
        if let Some(x) = d2 {
            out.push(((b & 15) << 4) | (x >> 2));
            if let Some(y) = d3 {
                out.push(((x & 3) << 6) | y);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn address_rules_table() {
        let cases: &[(&str, &[&str], bool)] = &[
            // Never allowed even if listed in allowed_hosts:
            ("169.254.169.254", &["169.254.169.254"], false),
            ("fe80::1", &["fe80::1"], false),
            ("0.0.0.0", &["0.0.0.0"], false),
            ("0.1.2.3", &["0.1.2.3"], false),
            ("::ffff:169.254.169.254", &["::ffff:169.254.169.254"], false),
            (
                "64:ff9b::169.254.169.254",
                &["64:ff9b::169.254.169.254"],
                false,
            ),
            ("64:ff9b::0.0.0.1", &["64:ff9b::0.0.0.1"], false),
            (
                "64:ff9b:1::169.254.169.254",
                &["64:ff9b:1::169.254.169.254"],
                false,
            ),
            // Private/loopback/NAT64-private: blocked by default, allowed when named in allowed_hosts:
            ("127.0.0.1", &[], false),
            ("127.0.0.1", &["127.0.0.1"], true),
            ("10.0.0.1", &[], false),
            ("10.0.0.1", &["10.0.0.1"], true),
            ("172.16.5.4", &[], false),
            ("192.168.1.10", &[], false),
            ("100.64.0.1", &[], false),
            ("::1", &[], false),
            ("::ffff:127.0.0.1", &[], false),
            ("64:ff9b::127.0.0.1", &[], false),
            ("64:ff9b:1::10.0.0.1", &[], false),
            // Public IPs: allowed:
            ("8.8.8.8", &[], true),
            ("2606:4700:4700::1111", &[], true),
        ];

        for &(host, allow, want_ok) in cases {
            let allowed: Vec<String> = allow.iter().map(|s| (*s).to_owned()).collect();
            let got = resolve_and_check(host, 5432, &allowed).await;
            assert_eq!(
                got.is_ok(),
                want_ok,
                "host={host} allow={allow:?} got={got:?}"
            );
        }
    }
}
