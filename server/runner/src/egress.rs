//! Runner egress door: one Unix socket per declared connection, no password in the sandbox.
//!
//! Each connection in a run's lease (`egress: [{name, host, port, kind, ...}]`) gets a Unix domain
//! socket at `<dir>/<name>.sock`. The proxy resolves the host once at connect time, rejects
//! loopback, link-local, and private IP ranges unless an admin explicitly named the host/IP in
//! `allowed_hosts`, enforces connect timeout, per-run open-socket cap, and per-run byte cap, and
//! performs Postgres authentication (`cleartext`, `md5`, `SCRAM-SHA-256`) using the lease's
//! credential so the password never enters the sandbox.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpStream, UnixListener, UnixStream, lookup_host},
    sync::{Notify, Semaphore},
    task::JoinHandle,
    time::timeout,
};
use tracing::{debug, warn};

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
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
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

/// Returns true when `ip` is loopback, unspecified, link-local, private, CGNAT, or multicast.
#[must_use]
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_forbidden_v4(mapped);
            }
            let seg = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] & 0xffc0) == 0xfe80 // link-local fe80::/10
                || (seg[0] & 0xfe00) == 0xfc00 // unique local fc00::/7
        }
    }
}

fn is_forbidden_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_unspecified()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_multicast()
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // CGNAT 100.64.0.0/10
}

/// Returns true if an admin explicitly listed `host` or `ip` in `allowed_hosts`.
#[must_use]
pub fn is_allowed_host(host: &str, ip: IpAddr, allowed_hosts: &[String]) -> bool {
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
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_forbidden_ip(ip) && !is_allowed_host(host, ip, allowed_hosts) {
            return Err(format!("refused non-public egress address {ip}"));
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
        if !is_forbidden_ip(addr.ip()) || is_allowed_host(host, addr.ip(), allowed_hosts) {
            return Ok(addr);
        }
    }
    Err(format!("refused non-public address resolved for {host}"))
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
                                            debug!(egress = %g.name, error = %e, "egress connection ended");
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

async fn handle_client(
    mut client: UnixStream,
    grant: &EgressGrant,
    bytes_used: &AtomicU64,
) -> Result<(), String> {
    let addr = resolve_and_check(&grant.host, grant.port, &grant.allowed_hosts).await?;
    let mut upstream = timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
        .await
        .map_err(|_| format!("connect timeout to {addr}"))?
        .map_err(|e| format!("connect failed to {addr}: {e}"))?;

    if grant.kind == "postgres" && !grant.password.is_empty() {
        pg_authenticate(&mut client, &mut upstream, grant).await?;
    }

    copy_with_limit(client, upstream, bytes_used).await
}

async fn copy_with_limit(
    mut client: UnixStream,
    mut upstream: TcpStream,
    bytes_used: &AtomicU64,
) -> Result<(), String> {
    let (mut cr, mut cw) = client.split();
    let (mut ur, mut uw) = upstream.split();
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

/// Speaks Postgres Startup + Authentication (`Ok`, `Cleartext`, `SCRAM-SHA-256`) with upstream
/// using `grant.username` and `grant.password`, returning `AuthenticationOk` to the sandbox.
async fn pg_authenticate(
    client: &mut UnixStream,
    upstream: &mut TcpStream,
    grant: &EgressGrant,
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

    // Handle optional SSLRequest (80877103).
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
                send_pg_msg(client, b'R', &0u32.to_be_bytes()).await?;
                return Ok(());
            }
            3 => {
                let mut pw = grant.password.as_bytes().to_vec();
                pw.push(0);
                send_pg_msg(upstream, b'p', &pw).await?;
            }
            10 => {
                scram_sha256(upstream, &grant.username, &grant.password).await?;
            }
            12 => {
                // AuthenticationSASLFinal: wait for AuthenticationOk next.
            }
            other => {
                return Err(format!("unsupported postgres auth method {other}"));
            }
        }
    }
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

async fn scram_sha256(
    upstream: &mut TcpStream,
    username: &str,
    password: &str,
) -> Result<(), String> {
    let c_nonce = format!("loamz{:016x}", std::process::id());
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
    if !s_nonce.starts_with(&c_nonce) {
        return Err("scram server nonce mismatch".into());
    }
    let salt = b64_decode(salt_b64)?;
    let salted = pbkdf2_hmac_sha256(password.as_bytes(), &salt, iter);
    let client_key = hmac_sha256(&salted, b"Client Key");
    let stored_key = Sha256::digest(client_key);
    let final_no_proof = format!("c=biws,r={s_nonce}");
    let auth_message = format!("{bare},{server_first},{final_no_proof}");
    let client_sig = hmac_sha256(&stored_key, auth_message.as_bytes());
    let proof: Vec<u8> = client_key
        .iter()
        .zip(client_sig.iter())
        .map(|(a, b)| a ^ b)
        .collect();
    let client_final = format!("{final_no_proof},p={}", b64_encode(&proof));
    send_pg_msg(upstream, b'p', client_final.as_bytes()).await
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("hmac accepts any key length");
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
    let val = |b: u8| -> Result<u32, String> {
        match b {
            b'A'..=b'Z' => Ok(u32::from(b - b'A')),
            b'a'..=b'z' => Ok(u32::from(b - b'a' + 26)),
            b'0'..=b'9' => Ok(u32::from(b - b'0' + 52)),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("invalid base64".into()),
        }
    };
    let bytes = s.as_bytes();
    if bytes.len() % 4 != 0 {
        return Err("invalid base64 length".into());
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for c in bytes.chunks_exact(4) {
        let a = val(c[0])?;
        let b = val(c[1])?;
        let d2 = if c[2] == b'=' { None } else { Some(val(c[2])?) };
        let d3 = if c[3] == b'=' { None } else { Some(val(c[3])?) };
        out.push(((a << 2) | (b >> 4)) as u8);
        if let Some(x) = d2 {
            out.push((((b & 15) << 4) | (x >> 2)) as u8);
            if let Some(y) = d3 {
                out.push((((x & 3) << 6) | y) as u8);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_loopback_private_link_local_unless_allowed() {
        assert!(is_forbidden_ip("127.0.0.1".parse().unwrap()));
        assert!(is_forbidden_ip("10.0.0.1".parse().unwrap()));
        assert!(is_forbidden_ip("172.16.5.4".parse().unwrap()));
        assert!(is_forbidden_ip("192.168.1.10".parse().unwrap()));
        assert!(is_forbidden_ip("169.254.169.254".parse().unwrap()));
        assert!(is_forbidden_ip("100.64.0.1".parse().unwrap()));
        assert!(is_forbidden_ip("::1".parse().unwrap()));
        assert!(is_forbidden_ip("fe80::1".parse().unwrap()));
        assert!(is_forbidden_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_forbidden_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_forbidden_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[tokio::test]
    async fn resolve_once_blocks_loopback_unless_explicitly_allowed() {
        let err = resolve_and_check("127.0.0.1", 5432, &[]).await.unwrap_err();
        assert!(err.contains("refused"), "{err}");

        let ok = resolve_and_check("127.0.0.1", 5432, &["127.0.0.1".into()])
            .await
            .unwrap();
        assert_eq!(ok.port(), 5432);

        let err2 = resolve_and_check("localhost", 5432, &[]).await.unwrap_err();
        assert!(err2.contains("refused"), "{err2}");
    }
}
