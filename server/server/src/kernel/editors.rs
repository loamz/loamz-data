//! Where people's code editors run (proposal 0010). The rest of the server sees only [`EditorHost`]: ask for a person's editor in a
//! workspace, hand it that person's token, stop it. Starting real containers is another service's job; here are the contract and
//! [`Fixed`], the one editor of a development machine.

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
}

impl DockerCli {
    #[must_use]
    pub fn new(image: &str, api_url: &str, console_url: &str) -> Self {
        Self {
            network: "loamz-ide".to_owned(),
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
}
