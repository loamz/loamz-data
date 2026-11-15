//! The runner egress door (proposal 0020).
//!
//! A sandboxed job with external connections declared in its lease is given a Unix domain socket
//! for each connection, under `<dir>/<name>.sock` (e.g. `/egress/<name>.sock`).
//!
//! When the sandboxed job connects to `<name>.sock`, the egress door proxies traffic
//! ONLY to the host and port named in that connection grant:
//! `EgressGrant { name, host, port, kind }`.
//!
//! Traffic to any unlisted destination is refused because the sandbox has no external network
//! access, and each Unix socket maps strictly to one host:port destination.
//!
//! When the lease ends, all egress sockets and proxy tasks are stopped and removed.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use tokio::{
    io::copy_bidirectional,
    net::{TcpStream, UnixListener},
    sync::Semaphore,
    task::JoinHandle,
    time::timeout,
};
use tracing::{debug, warn};

/// Connection timeout when reaching the upstream host.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Max concurrent connections per egress door socket.
const MAX_CONNECTIONS: usize = 64;

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
pub struct EgressGrant {
    pub name: String,
    pub host: String,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub kind: String,
}

impl EgressGrant {
    #[must_use]
    pub fn target_port(&self) -> u16 {
        if let Some(p) = self.port
            && p > 0
        {
            return p;
        }
        match self.kind.as_str() {
            "postgres" => 5432,
            "mysql" => 3306,
            "https" => 443,
            _ => 80,
        }
    }
}

pub struct EgressDoors {
    dir: PathBuf,
    tasks: Vec<JoinHandle<()>>,
    sockets: Vec<PathBuf>,
}

impl EgressDoors {
    /// Starts egress door sockets in `dir` for each grant.
    ///
    /// # Errors
    /// Returns an error if the directory or socket cannot be created.
    pub fn start(dir: &Path, grants: &[EgressGrant]) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut tasks = Vec::new();
        let mut sockets = Vec::new();

        for grant in grants {
            let socket_path = dir.join(format!("{}.sock", grant.name));
            if socket_path.exists() {
                let _ = std::fs::remove_file(&socket_path);
            }
            let listener = UnixListener::bind(&socket_path)?;
            let grant_clone = grant.clone();
            let permits = Arc::new(Semaphore::new(MAX_CONNECTIONS));

            let task = tokio::spawn(async move {
                while let Ok((mut client, _)) = listener.accept().await {
                    let Ok(permit) = permits.clone().try_acquire_owned() else {
                        warn!(
                            egress = %grant_clone.name,
                            "egress door: max concurrent connections reached"
                        );
                        continue;
                    };
                    let host = grant_clone.host.clone();
                    let port = grant_clone.target_port();
                    tokio::spawn(async move {
                        let _permit = permit;
                        let addr = format!("{host}:{port}");
                        match timeout(CONNECT_TIMEOUT, TcpStream::connect(&addr)).await {
                            Ok(Ok(mut upstream)) => {
                                let _ = copy_bidirectional(&mut client, &mut upstream).await;
                            }
                            Ok(Err(e)) => {
                                debug!(
                                    destination = %addr,
                                    error = %e,
                                    "egress door: upstream connection failed"
                                );
                            }
                            Err(_) => {
                                debug!(
                                    destination = %addr,
                                    "egress door: upstream connection timed out"
                                );
                            }
                        }
                    });
                }
            });

            tasks.push(task);
            sockets.push(socket_path);
        }

        Ok(Self {
            dir: dir.to_path_buf(),
            tasks,
            sockets,
        })
    }

    #[must_use]
    pub fn sockets(&self) -> &[PathBuf] {
        &self.sockets
    }

    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Drop for EgressDoors {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
        for socket in &self.sockets {
            let _ = std::fs::remove_file(socket);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, UnixStream};

    #[tokio::test]
    async fn egress_door_proxies_to_target_tcp_listener() {
        // 1. Start a fake upstream TCP server on loopback
        let tcp_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = tcp_listener.local_addr().unwrap().port();

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = tcp_listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    if let Ok(n) = stream.read(&mut buf).await
                        && n > 0
                    {
                        let _ = stream.write_all(&buf[..n]).await;
                    }
                });
            }
        });

        // 2. Start EgressDoors pointing to that port
        let dir = std::env::temp_dir().join(format!("egress-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let grant = EgressGrant {
            name: "test_db".to_owned(),
            host: "127.0.0.1".to_owned(),
            port: Some(port),
            kind: "postgres".to_owned(),
        };

        let doors = EgressDoors::start(&dir, &[grant]).unwrap();
        assert_eq!(doors.sockets().len(), 1);
        let sock_path = doors.sockets()[0].clone();
        assert!(sock_path.exists());

        // 3. Connect via Unix socket and verify echo
        let mut client = UnixStream::connect(&sock_path).await.unwrap();
        client.write_all(b"HELLO_EGRESS").await.unwrap();

        let mut resp = [0u8; 1024];
        let n = client.read(&mut resp).await.unwrap();
        assert_eq!(&resp[..n], b"HELLO_EGRESS");

        // 4. Drop doors and verify socket cleaned up
        drop(doors);
        assert!(!sock_path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
