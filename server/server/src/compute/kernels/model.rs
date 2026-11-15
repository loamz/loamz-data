//! Pure model definitions and validation for Jupyter kernels.

use serde::{Deserialize, Serialize};

/// An idle kernel is stopped after 30 minutes with no traffic.
pub const IDLE_TIMEOUT_MS: i64 = 30 * 60 * 1000;

pub const DEFAULT_ENVIRONMENT: &str = "default";
pub const DEFAULT_KERNEL_NAME: &str = "python3";

pub const STATE_STARTING: &str = "starting";
pub const STATE_RUNNING: &str = "running";
pub const STATE_TERMINATING: &str = "terminating";
pub const STATE_TERMINATED: &str = "terminated";

pub const STATES: [&str; 4] = [
    STATE_STARTING,
    STATE_RUNNING,
    STATE_TERMINATING,
    STATE_TERMINATED,
];

#[must_use]
pub fn is_active(state: &str) -> bool {
    matches!(state, STATE_STARTING | STATE_RUNNING)
}

#[must_use]
pub fn is_idle(last_activity_ms: i64, now: i64) -> bool {
    now.saturating_sub(last_activity_ms) >= IDLE_TIMEOUT_MS
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kernel {
    pub id: String,
    pub org_id: String,
    pub workspace_id: String,
    pub target_id: String,
    pub run_id: String,
    pub name: String,
    pub environment: String,
    pub state: String,
    pub created_by: String,
    pub created_ms: i64,
    pub last_activity_ms: i64,
    pub terminated_ms: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct StartKernelRequest {
    pub compute: String,
    #[serde(default)]
    pub environment: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct KernelResponse {
    pub id: String,
    pub state: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct KernelSummary {
    pub id: String,
    pub name: String,
    pub compute: String,
    pub environment: String,
    pub state: String,
    pub created_by: String,
    pub created_ms: i64,
    pub last_activity_ms: i64,
}

impl Kernel {
    #[must_use]
    pub fn summary(&self, compute_name: &str) -> KernelSummary {
        KernelSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            compute: compute_name.to_owned(),
            environment: self.environment.clone(),
            state: self.state.clone(),
            created_by: self.created_by.clone(),
            created_ms: self.created_ms,
            last_activity_ms: self.last_activity_ms,
        }
    }
}
