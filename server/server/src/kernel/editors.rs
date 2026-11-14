//! Where people's code editors run (proposal 0010). The rest of the server sees only [`EditorHost`]: ask for a person's editor in a
//! workspace, hand it that person's token, stop it. Starting real containers is another service's job; here are the contract and
//! [`Fixed`], the one editor of a development machine.

use async_trait::async_trait;

use super::error::Result;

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
