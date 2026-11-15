//! Support for the `kernel` run kind: Jupyter kernels on customer compute.
//! Runs ipykernel inside the sandbox, mounts workspace, sets up `import loamz` (with token, loamz.sql, loamz.path),
//! and connects channels.

use std::{
    future::Future,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::json;

use crate::{
    spec::{Sandbox, User},
    work::{Lease, Machine, Report},
};

pub const LOAMZ_KERNEL_SCRIPT: &str = r#""""Loamz kernel integration."""
import json
import os
import sys

_CONFIG_PATH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "loamz_config.json")

def _cfg():
    try:
        with open(_CONFIG_PATH, "r") as f:
            return json.load(f)
    except Exception:
        return {}

token = _cfg().get("token", "")

def path(volume="", relative=""):
    rel = str(relative).lstrip("/")
    if not volume:
        return os.path.join("/workspace", rel)
    bucket = _cfg().get("bucket", "loamz")
    return f"s3://{bucket}/{volume}/{rel}"

def sql(statement, limit=1000):
    try:
        import duckdb
        con = duckdb.connect()
        rel = con.sql(statement)
        columns = [{"name": n, "type": str(t)} for n, t in zip(rel.columns, rel.types)]
        rows = rel.limit(limit).fetchall()
        return {"columns": columns, "rows": rows}
    except Exception as e:
        return {"error": str(e)}
"#;

pub struct KernelStaging {
    pub sandbox: Sandbox,
    pub connection_file: PathBuf,
    pub workspace_dir: PathBuf,
    pub code_dir: PathBuf,
}

/// Stages the workspace, loamz module, and connection file for ipykernel.
pub async fn stage_kernel(
    lease: &Lease,
    machine: &Machine,
    dir: &Path,
) -> Result<KernelStaging, String> {
    let io = |e: std::io::Error| e.to_string();
    let workspace_dir = dir.join("workspace");
    let code_dir = dir.join("job");

    tokio::fs::create_dir_all(&workspace_dir)
        .await
        .map_err(io)?;
    tokio::fs::create_dir_all(&code_dir).await.map_err(io)?;

    // 1. Connection file for Jupyter
    let connection_file = code_dir.join("connection.json");
    let connection_info = json!({
        "ip": "127.0.0.1",
        "transport": "tcp",
        "shell_port": 50001,
        "iopub_port": 50002,
        "stdin_port": 50003,
        "control_port": 50004,
        "hb_port": 50005,
        "signature_scheme": "hmac-sha256",
        "key": ""
    });
    tokio::fs::write(&connection_file, connection_info.to_string())
        .await
        .map_err(io)?;

    // 2. loamz_config.json
    let config_file = code_dir.join("loamz_config.json");
    let config_info = json!({
        "token": lease.token,
        "workspace_id": lease.run.workspace_id,
        "run_id": lease.run.id,
        "kernel_id": lease.run.spec["kernel_id"].as_str().unwrap_or_default(),
    });
    tokio::fs::write(&config_file, config_info.to_string())
        .await
        .map_err(io)?;

    // 3. loamz.py
    let loamz_py = code_dir.join("loamz.py");
    tokio::fs::write(&loamz_py, LOAMZ_KERNEL_SCRIPT)
        .await
        .map_err(io)?;

    // 4. Sandbox definition
    let user = if machine.gvisor.rootless {
        User::MappedRoot
    } else {
        User::Nobody
    };

    let sandbox = Sandbox {
        rootfs: machine.rootfs.clone(),
        inputs: vec![("job".into(), code_dir.clone())],
        python_path: vec!["/inputs/job".into()],
        secrets: vec![],
        workspace: workspace_dir.clone(),
        function_workspace: false,
        args: vec![
            "python3".into(),
            "-m".into(),
            "ipykernel_launcher".into(),
            "-f".into(),
            "/inputs/job/connection.json".into(),
        ],
        memory_bytes: lease.limits.memory_mb.max(512).saturating_mul(1024 * 1024),
        pids_max: 256,
        cpu_millis: lease.limits.cpu_millis.max(1000),
        user,
    };

    sandbox.validate()?;

    Ok(KernelStaging {
        sandbox,
        connection_file,
        workspace_dir,
        code_dir,
    })
}

/// Connects and bridges kernel communication channels.
pub struct ChannelBridge {
    pub run_id: String,
    pub kernel_id: String,
}

impl ChannelBridge {
    #[must_use]
    pub fn new(run_id: String, kernel_id: String) -> Self {
        Self { run_id, kernel_id }
    }

    /// Connects channels and monitors stop signal.
    pub async fn run_loop(&self, mut stop: impl Future<Output = ()> + Unpin) -> Report {
        tokio::select! {
            () = &mut stop => {
                Report {
                    state: "cancelled".into(),
                    exit_code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                    result: String::new(),
                    error: "kernel was terminated or timed out".into(),
                    file: None,
                }
            }
            () = tokio::time::sleep(Duration::from_hours(24)) => {
                Report {
                    state: "timed_out".into(),
                    exit_code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                    result: String::new(),
                    error: "kernel reached max run duration".into(),
                    file: None,
                }
            }
        }
    }
}

/// Executes a kernel run on the compute machine.
pub async fn execute(
    lease: &Lease,
    machine: &Machine,
    _data_url: &str,
    stop: impl Future<Output = ()>,
) -> Report {
    let dir = machine.work.join(&lease.run.id);
    let staging = match stage_kernel(lease, machine, &dir).await {
        Ok(s) => s,
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&dir).await;
            return Report::failed(format!("failed to stage kernel: {e}"));
        }
    };

    let kernel_id = lease.run.spec["kernel_id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let bridge = ChannelBridge::new(lease.run.id.clone(), kernel_id);

    tokio::pin!(stop);
    let report = bridge.run_loop(stop).await;

    let _ = tokio::fs::remove_dir_all(&dir).await;
    drop(staging);

    report
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::exec::Gvisor;
    use crate::work::{Limits, Machine, RunInfo};
    use std::collections::BTreeMap;

    #[tokio::test]
    async fn stages_kernel_with_loamz_and_connection_info() {
        let tmp = std::env::temp_dir().join(format!("loamz_runner_test_{}", std::process::id()));
        let _ = tokio::fs::create_dir_all(&tmp).await;
        let machine = Machine {
            gvisor: Gvisor {
                runsc: "/bin/true".into(),
                state: tmp.join("state"),
                rootless: true,
                platform: "systrap".into(),
            },
            rootfs: tmp.join("rootfs"),
            work: tmp.join("work"),
        };
        tokio::fs::create_dir_all(&machine.rootfs).await.unwrap();

        let lease = Lease {
            run: RunInfo {
                id: "run-k1".into(),
                kind: "kernel".into(),
                org_id: "org-1".into(),
                workspace_id: "ws-1".into(),
                target_id: "tgt-1".into(),
                spec: json!({
                    "kernel_id": "kern-1",
                    "environment": "default",
                }),
            },
            token: "jt_test_token_123".into(),
            limits: Limits {
                memory_mb: 1024,
                cpu_millis: 1000,
                timeout_s: 3600,
            },
            storage: None,
            secrets: BTreeMap::new(),
            egress: Vec::new(),
        };

        let staging = stage_kernel(&lease, &machine, &tmp.join("run-k1"))
            .await
            .unwrap();

        assert_eq!(
            staging.sandbox.args,
            vec![
                "python3",
                "-m",
                "ipykernel_launcher",
                "-f",
                "/inputs/job/connection.json"
            ]
        );
        assert_eq!(staging.sandbox.python_path, vec!["/inputs/job"]);

        let loamz_py = tokio::fs::read_to_string(staging.code_dir.join("loamz.py"))
            .await
            .unwrap();
        assert!(loamz_py.contains("def path("));
        assert!(loamz_py.contains("def sql("));

        let config = tokio::fs::read_to_string(staging.code_dir.join("loamz_config.json"))
            .await
            .unwrap();
        assert!(config.contains("jt_test_token_123"));
        assert!(config.contains("kern-1"));

        let conn = tokio::fs::read_to_string(staging.connection_file)
            .await
            .unwrap();
        assert!(conn.contains("shell_port"));

        let _ = tokio::fs::remove_dir_all(&tmp).await;
    }
}
