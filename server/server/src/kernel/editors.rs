//! Where people's code editors run (proposal 0010). The rest of the server sees only [`EditorHost`]: ask for a person's editor in a
//! workspace, hand it that person's token, stop it. Starting real containers is another service's job; here are the contract and
//! [`Fixed`], the one editor of a development machine.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use async_trait::async_trait;

use super::error::{Error, Result};

/// How far an editor has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Starting,
    Running,
    Failed,
}

impl State {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Failed => "failed",
        }
    }
}

/// One person's editor in one workspace: how it is doing, and the private address the proxy reaches it at (a host and port, never
/// shown to the browser).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editor {
    pub state: State,
    pub upstream: String,
}

#[async_trait]
pub trait EditorHost: Send + Sync {
    /// Starts the person's editor if it is not running (or wakes it) and gives it their current token. Returns at once: an editor that
    /// is still starting says so, and the caller asks again.
    async fn ensure(&self, person: &str, workspace: &str, token: &str) -> Result<Editor>;

    /// Stops the person's editor. Stopping one that is not running is fine.
    async fn stop(&self, person: &str, workspace: &str) -> Result<()>;

    /// The editor, or None when it is not running.
    async fn status(&self, person: &str, workspace: &str) -> Result<Option<Editor>>;

    /// Stops the editors nobody has had open for `idle`; returns how many it stopped. A stopped editor costs nothing and starts again,
    /// with the person's files, the next time they open the Workspace. A host that cannot tell leaves editors running.
    async fn sweep(&self, _idle: Duration) -> Result<usize> {
        Ok(0)
    }
}

/// Looks for idle editors once a minute, for as long as the server runs.
pub async fn sweep_forever(host: std::sync::Arc<dyn EditorHost>, idle: Duration) {
    let mut tick = tokio::time::interval(Duration::from_mins(1));
    loop {
        tick.tick().await;
        match host.sweep(idle).await {
            Ok(0) => {}
            Ok(n) => tracing::info!(stopped = n, "idle editors stopped"),
            Err(e) => tracing::warn!(error = %e, "the idle editor check failed"),
        }
    }
}

/// How many browsers are connected to an editor, from the editor's `/proc/net/tcp` and `tcp6` together: connections established to port 3000
/// from anywhere but the editor itself (its own readiness check is one). An open tab keeps one open; a closed tab leaves none.
#[must_use]
pub fn connections(proc_net: &str) -> usize {
    proc_net
        .lines()
        .filter_map(|line| {
            let mut f = line.split_whitespace().skip(1);
            let (local, remote, state) = (f.next()?, f.next()?, f.next()?);
            (state == "01" && local.ends_with(":0BB8") && !remote.contains("0100007F:"))
                .then_some(())
        })
        .count()
}

/// Remembers since when each editor has had nobody connected, and says which have been idle long enough.
#[derive(Default)]
pub struct Idle(Mutex<HashMap<String, Instant>>);

impl Idle {
    /// Notes one look at an editor; true when it has been unused for `idle` or more.
    pub fn due(&self, name: &str, connected: bool, now: Instant, idle: Duration) -> bool {
        let mut quiet = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if connected {
            quiet.remove(name);
            return false;
        }
        let since = *quiet.entry(name.to_owned()).or_insert(now);
        now.duration_since(since) >= idle
    }

    pub fn forget(&self, name: &str) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(name);
    }
}

/// The one editor of a development machine, at a fixed address, shared by everyone who asks (`LOAMZ_DATA_IDE_UPSTREAM`). It has no
/// way to hand a token over or to stop: development only.
pub struct Fixed {
    upstream: String,
}

impl Fixed {
    #[must_use]
    pub fn new(upstream: &str) -> Self {
        Self {
            upstream: upstream.to_owned(),
        }
    }
}

#[async_trait]
impl EditorHost for Fixed {
    async fn ensure(&self, _person: &str, _workspace: &str, _token: &str) -> Result<Editor> {
        Ok(Editor {
            state: State::Running,
            upstream: self.upstream.clone(),
        })
    }

    async fn stop(&self, _person: &str, _workspace: &str) -> Result<()> {
        Ok(())
    }

    async fn status(&self, _person: &str, _workspace: &str) -> Result<Option<Editor>> {
        Ok(Some(Editor {
            state: State::Running,
            upstream: self.upstream.clone(),
        }))
    }
}

/// One editor container per person and workspace, started with the Docker command line (`LOAMZ_DATA_IDE_IMAGE`). Development and the
/// first beta host only: the server needs the Docker socket, which production keeps out of reach in a small manager (proposal 0010).
pub struct DockerCli {
    image: String,
    api_url: String,
    console_url: String,
    /// The private network the editors and the proxy share; nothing else can reach an editor.
    network: String,
    idle: Idle,
}

impl DockerCli {
    #[must_use]
    pub fn new(image: &str, api_url: &str, console_url: &str) -> Self {
        Self {
            network: "loamz-ide".to_owned(),
            idle: Idle::default(),
            image: image.to_owned(),
            api_url: api_url.trim_end_matches('/').to_owned(),
            console_url: console_url.trim_end_matches('/').to_owned(),
        }
    }

    /// A name that says nothing about the person: a short hash of workspace and person.
    fn name(person: &str, workspace: &str) -> String {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(format!("{workspace}\n{person}").as_bytes());
        let hex = digest.iter().take(8).fold(String::new(), |mut out, b| {
            use std::fmt::Write;
            let _ = write!(out, "{b:02x}");
            out
        });
        format!("loamz-ide-{hex}")
    }

    async fn docker(args: &[&str], stdin: Option<&str>) -> Result<(bool, String)> {
        use tokio::{io::AsyncWriteExt, process::Command};
        let mut cmd = Command::new("docker");
        cmd.args(args)
            .stdin(if stdin.is_some() {
                std::process::Stdio::piped()
            } else {
                std::process::Stdio::null()
            })
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| Error::Unavailable(format!("docker is not available: {e}")))?;
        if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
            let _ = pipe.write_all(text.as_bytes()).await;
        }
        let out = child
            .wait_with_output()
            .await
            .map_err(|e| Error::Unavailable(format!("docker did not answer: {e}")))?;
        Ok((
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        ))
    }

    /// The editor's address on the private network the proxy shares with it: the container's name, if it is running.
    async fn upstream(name: &str) -> Result<Option<String>> {
        let (ok, out) = Self::docker(&["inspect", "-f", "{{.State.Running}}", name], None).await?;
        Ok((ok && out == "true").then(|| format!("{name}:3000")))
    }

    async fn ready(name: &str) -> bool {
        Self::docker(
            &["exec", name, "bash", "-c", "echo > /dev/tcp/127.0.0.1/3000"],
            None,
        )
        .await
        .is_ok_and(|(ok, _)| ok)
    }
}

#[async_trait]
impl EditorHost for DockerCli {
    async fn ensure(&self, person: &str, workspace: &str, token: &str) -> Result<Editor> {
        let name = Self::name(person, workspace);
        let (mut exists, _) =
            Self::docker(&["inspect", "-f", "{{.State.Running}}", &name], None).await?;
        if exists {
            // A new image (an update of the editor, its extension or its settings) replaces the container; the person's files are in their volume.
            let (_, have) = Self::docker(&["inspect", "-f", "{{.Image}}", &name], None).await?;
            let (_, want) =
                Self::docker(&["image", "inspect", "-f", "{{.Id}}", &self.image], None).await?;
            if !want.is_empty() && have != want {
                let _ = Self::docker(&["rm", "-f", &name], None).await?;
                exists = false;
            }
        }
        if exists {
            let _ = Self::docker(&["start", &name], None).await?;
        } else {
            let tracking = format!("{}/api/v1/workspaces/{workspace}/mlflow", self.api_url);
            let (ok, out) = Self::docker(
                &[
                    "run",
                    "-d",
                    "--init",
                    "--name",
                    &name,
                    "--label",
                    "loamz.ide=1",
                    "--memory",
                    "1g",
                    "--cpus",
                    "1",
                    "--pids-limit",
                    "512",
                    "--add-host",
                    "host.docker.internal:host-gateway",
                    "--network",
                    &self.network,
                    "--tmpfs",
                    "/run/loamz:uid=1000,gid=1000,mode=700",
                    "-v",
                    &format!("{name}:/home/workspace"),
                    "-e",
                    &format!("LOAMZ_URL={}", self.api_url),
                    "-e",
                    &format!("LOAMZ_CONSOLE_URL={}", self.console_url),
                    "-e",
                    "LOAMZ_TOKEN_FILE=/run/loamz/token",
                    "-e",
                    &format!("LOAMZ_WORKSPACE={workspace}"),
                    "-e",
                    &format!("MLFLOW_TRACKING_URI={tracking}"),
                    "-e",
                    &format!("OTEL_EXPORTER_OTLP_ENDPOINT={tracking}"),
                    &self.image,
                ],
                None,
            )
            .await?;
            if !ok {
                tracing::warn!(output = %out, "the editor container did not start");
                return Ok(Editor {
                    state: State::Failed,
                    upstream: String::new(),
                });
            }
        }
        // The person's current token, in a file only the editor's user can read; the SDK, CLI and extension read it on every call.
        let (ok, _) = Self::docker(
            &[
                "exec",
                "-i",
                &name,
                "sh",
                "-c",
                "umask 077; cat > /run/loamz/token.new && mv /run/loamz/token.new /run/loamz/token",
            ],
            Some(token),
        )
        .await?;
        if !ok {
            return Ok(Editor {
                state: State::Starting,
                upstream: String::new(),
            });
        }
        let Some(upstream) = Self::upstream(&name).await? else {
            return Ok(Editor {
                state: State::Starting,
                upstream: String::new(),
            });
        };
        let state = if Self::ready(&name).await {
            State::Running
        } else {
            State::Starting
        };
        Ok(Editor { state, upstream })
    }

    async fn stop(&self, person: &str, workspace: &str) -> Result<()> {
        let _ = Self::docker(&["stop", "-t", "5", &Self::name(person, workspace)], None).await?;
        Ok(())
    }

    async fn status(&self, person: &str, workspace: &str) -> Result<Option<Editor>> {
        let name = Self::name(person, workspace);
        let Some(upstream) = Self::upstream(&name).await? else {
            return Ok(None);
        };
        let state = if Self::ready(&name).await {
            State::Running
        } else {
            State::Starting
        };
        Ok(Some(Editor { state, upstream }))
    }

    async fn sweep(&self, idle: Duration) -> Result<usize> {
        let (_, names) = Self::docker(
            &[
                "ps",
                "--filter",
                "label=loamz.ide=1",
                "--format",
                "{{.Names}}",
            ],
            None,
        )
        .await?;
        let mut stopped = 0;
        for name in names.lines().map(str::trim).filter(|n| !n.is_empty()) {
            let (ok, net) = Self::docker(
                &["exec", name, "sh", "-c", "cat /proc/net/tcp /proc/net/tcp6"],
                None,
            )
            .await?;
            if !ok {
                continue;
            }
            if self
                .idle
                .due(name, connections(&net) > 0, Instant::now(), idle)
            {
                let _ = Self::docker(&["stop", "-t", "5", name], None).await?;
                self.idle.forget(name);
                stopped += 1;
            }
        }
        Ok(stopped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n";

    #[test]
    fn only_outside_connections_to_the_editor_count() {
        let net = format!(
            "{HEAD}   0: 00000000:0BB8 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 1\n   1: 0200A8C0:0BB8 0400A8C0:D2F2 01 00000000:00000000 00:00000000 00000000  1000 0 2\n   2: 0100007F:0BB8 0100007F:9C40 01 00000000:00000000 00:00000000 00000000  1000 0 3\n   3: 0200A8C0:1F90 0400A8C0:D2F2 01 00000000:00000000 00:00000000 00000000  1000 0 4\n"
        );
        assert_eq!(connections(&net), 1);
        assert_eq!(connections(HEAD), 0);
    }

    #[test]
    fn an_editor_is_idle_only_after_the_whole_wait() {
        let idle = Idle::default();
        let t0 = Instant::now();
        let wait = Duration::from_mins(30);
        assert!(
            !idle.due("a", false, t0, wait),
            "the first quiet look starts the clock"
        );
        assert!(!idle.due("a", false, t0 + Duration::from_secs(1799), wait));
        assert!(idle.due("a", false, t0 + wait, wait));
        assert!(
            !idle.due("a", true, t0 + wait, wait),
            "a browser coming back resets it"
        );
        assert!(!idle.due("a", false, t0 + wait, wait));
    }
}
