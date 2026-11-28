//! A real model served in a real gVisor sandbox. Skipped unless everything is given:
//!   `LOAMZ_RUNSC` (gVisor), `LOAMZ_SERVING_ROOTFS` (built by `server/runner/rootfs/build.sh --serving`), and
//!   `LOAMZ_MLFLOW_PYTHON` (a Python with `MLflow` and scikit-learn, to save the model: default `~/.cache/loamz/mlflow-venv/bin/python`).
//! Set `LOAMZ_PLATFORM=ptrace` where systrap cannot start (WSL2), and `LOAMZ_ROOTLESS=1` when not root.
//!
//! It saves a scikit-learn model with `mlflow.sklearn.save_model`, lets the runner download it from a server that follows the Data
//! server's contract (the harness in `support`), serves it, relays calls through `next` and `respond`, compares the answers with
//! `load_model(...).predict(...)`, then cancels and checks that the sandbox is gone.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use loamz_runner::{
    exec::Gvisor,
    serve,
    work::{Lease, Machine},
};
use serde_json::{Value, json};
use support::{Response, serve as http};
use tokio::sync::{Notify, watch};

fn python() -> PathBuf {
    std::env::var("LOAMZ_MLFLOW_PYTHON").map_or_else(
        |_| {
            PathBuf::from(std::env::var("HOME").unwrap())
                .join(".cache/loamz/mlflow-venv/bin/python")
        },
        PathBuf::from,
    )
}

/// Saves a model with `MLflow`'s own API, and prints what the same model predicts for the given rows.
fn save_model(folder: &Path, rows: &Value) -> Value {
    let script = r"
import json, sys, mlflow.sklearn, numpy as np
from sklearn.linear_model import LinearRegression
folder, rows = sys.argv[1], json.loads(sys.argv[2])
x = np.array([[1.0, 2.0], [2.0, 1.0], [3.0, 5.0], [4.0, 3.0], [5.0, 8.0]])
y = x @ np.array([2.0, -1.0]) + 3.0
mlflow.sklearn.save_model(LinearRegression().fit(x, y), folder)
print(json.dumps(mlflow.sklearn.load_model(folder).predict(np.array(rows)).tolist()))
";
    let out = std::process::Command::new(python())
        .args(["-I", "-c", script])
        .arg(folder)
        .arg(rows.to_string())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn files_of(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let name = path
                    .strip_prefix(folder)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                out.push((name, std::fs::read(&path).unwrap()));
            }
        }
    }
    out
}

/// The server's side of one serve run: the model's files, a queue of calls for `next`, and the answers `respond` was given.
#[derive(Default)]
struct Relay {
    calls: Mutex<Vec<(String, Value)>>,
    answers: Mutex<Vec<(String, Value)>>,
    arrived: Notify,
}

#[allow(clippy::too_many_lines)]
#[tokio::test]
#[ignore = "requires gVisor, a serving root filesystem, and a Python with MLflow and scikit-learn"]
async fn a_scikit_learn_model_is_served_in_gvisor_and_stops_when_cancelled() {
    let runsc = PathBuf::from(std::env::var("LOAMZ_RUNSC").expect("set LOAMZ_RUNSC"));
    let serving_rootfs =
        PathBuf::from(std::env::var("LOAMZ_SERVING_ROOTFS").expect("set LOAMZ_SERVING_ROOTFS"));
    let rootless = std::env::var("LOAMZ_ROOTLESS").is_ok();
    let dir = std::env::temp_dir().join(format!("loamz-serving-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let rows = json!([[1.5, 2.5], [10.0, -3.0]]);
    let expected = save_model(&dir.join("saved"), &rows);
    let model_files = Arc::new(files_of(&dir.join("saved")));
    let relay = Arc::new(Relay::default());

    let base = http({
        let (model_files, relay) = (Arc::clone(&model_files), Arc::clone(&relay));
        move |request| {
            let (model_files, relay) = (Arc::clone(&model_files), Arc::clone(&relay));
            async move {
                assert_eq!(request.authorization.as_deref(), Some("Bearer agt_test"));
                let root = "/api/v1/agent/serve/run-1/";
                let Some(tail) = request.path.strip_prefix(root) else {
                    return Response::empty(404);
                };
                if tail == "files" {
                    let listing: Vec<Value> = model_files.iter().map(|(p, b)| json!({"path": p, "size": b.len()})).collect();
                    return Response::json(200, &json!({"version": "1", "logged_model": "m-1", "files": listing}));
                }
                if let Some(path) = tail.strip_prefix("files/") {
                    let path = path.replace("%20", " ");
                    return model_files.iter().find(|(p, _)| *p == path).map_or_else(|| Response::empty(404), |(_, b)| Response::bytes(b));
                }
                if tail.starts_with("next") {
                    for _ in 0..40 {
                        if let Some((id, body)) = relay.calls.lock().unwrap().pop() {
                            return Response::json(200, &json!({"id": id, "body": body, "content_type": "application/json"}));
                        }
                        let _ = tokio::time::timeout(Duration::from_millis(250), relay.arrived.notified()).await;
                    }
                    return Response::empty(204);
                }
                if let Some(id) = tail.strip_prefix("respond/") {
                    let answer: Value = serde_json::from_slice(&request.body).unwrap();
                    relay.answers.lock().unwrap().push((id.to_owned(), answer));
                    return Response::empty(204);
                }
                Response::empty(404)
            }
        }
    })
    .await;

    let machine = Machine {
        gvisor: Gvisor {
            runsc,
            state: dir.join("state"),
            rootless,
            platform: std::env::var("LOAMZ_PLATFORM").unwrap_or_else(|_| "systrap".into()),
        },
        rootfs: dir.join("unused"),
        serving_rootfs: Some(serving_rootfs),
        work: dir.join("work"),
    };
    let lease: Lease = serde_json::from_value(json!({
        "run": {"id": "run-1", "kind": "serve", "org_id": "o", "target_id": "t", "workspace_id": "w", "spec": {}},
        "token": "", "limits": {"memory_mb": 1024, "cpu_millis": 1000, "timeout_s": 0},
    }))
    .unwrap();

    let (ready_tx, mut ready_rx) = watch::channel(false);
    let (stop_tx, mut stop_rx) = watch::channel(false);
    let mut running = tokio::spawn({
        let (machine, lease, base) = (machine.clone(), lease, base.clone());
        async move {
            serve::execute(&lease, &machine, &base, "agt_test", ready_tx, async move {
                let _ = stop_rx.wait_for(|stop| *stop).await;
            })
            .await
        }
    });

    tokio::select! {
        ready = tokio::time::timeout(Duration::from_secs(90), ready_rx.wait_for(|ready| *ready)) => {
            if ready.expect("the model server became ready in time").is_err() {
                let report = (&mut running).await.unwrap();
                panic!("the run ended before it was ready: {} | stdout: {} | stderr: {}", report.error, report.stdout, report.stderr);
            }
        }
        report = &mut running => {
            let report = report.unwrap();
            panic!("the run ended before it was ready: {} | stdout: {} | stderr: {}", report.error, report.stdout, report.stderr);
        }
    }

    // Two calls, one after the other, each compared with MLflow's own prediction.
    let call = |id: &str, body: Value| {
        relay.calls.lock().unwrap().push((id.to_owned(), body));
        relay.arrived.notify_one();
    };
    let answer = |id: &'static str| {
        let relay = Arc::clone(&relay);
        async move {
            for _ in 0..200 {
                if let Some(found) = relay.answers.lock().unwrap().iter().find(|(i, _)| i == id) {
                    return found.1.clone();
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            panic!("no answer for {id}");
        }
    };
    call("c1", json!({"inputs": rows}));
    let first = answer("c1").await;
    assert_eq!(first["status"], 200, "{first}");
    assert_eq!(first["content_type"], "application/json");
    assert_eq!(first["body"]["predictions"], expected);
    call(
        "c2",
        json!({"dataframe_split": {"columns": ["0", "1"], "data": [[1.5, 2.5]]}}),
    );
    let second = answer("c2").await;
    assert_eq!(second["status"], 200, "{second}");
    assert_eq!(second["body"]["predictions"][0], expected[0]);
    // A request the model rejects keeps the model's own status.
    call("c3", json!({"inputs": [[1.0]]}));
    let bad = answer("c3").await;
    assert!(
        (400..500).contains(&bad["status"].as_u64().unwrap()),
        "{bad}"
    );

    // Cancel: the run ends as cancelled, its sandbox is gone, and its folder is removed.
    stop_tx.send(true).unwrap();
    let report = tokio::time::timeout(Duration::from_secs(30), running)
        .await
        .expect("it stopped")
        .unwrap();
    assert_eq!(
        report.state, "cancelled",
        "{} {}",
        report.error, report.stderr
    );
    let state = std::process::Command::new(&machine.gvisor.runsc)
        .args(["--root"])
        .arg(&machine.gvisor.state)
        .args(if rootless {
            vec!["--rootless", "--ignore-cgroups"]
        } else {
            vec![]
        })
        .args(["list", "-q"])
        .output()
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&state.stdout).contains("run-1"),
        "the sandbox is gone"
    );
    assert!(
        !machine.work.join("run-1").exists(),
        "the run's folder is removed"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
