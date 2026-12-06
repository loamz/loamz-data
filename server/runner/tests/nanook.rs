//! SQL on a real Polars Nanook cluster, on a local Ray cluster: the agent's helper starts it, answers statements on it, keeps it warm,
//! refuses file reads and writes, and stops it when closed. Ignored by default. Start Ray (`ray start --head`), then:
//!
//! ```sh
//! LOAMZ_NANOOK_PROVIDER=ray LOAMZ_NANOOK_PYTHON=<venv>/bin/python LOAMZ_NANOOK_WORKSPACE=<name> \
//!   LOAMZ_NANOOK_CLIENT_ID_FILE=<file> LOAMZ_NANOOK_CLIENT_SECRET_FILE=<file> LOAMZ_NANOOK_RAY_ADDRESS=127.0.0.1:6379 \
//!   cargo test -p loamz-runner --test nanook -- --ignored
//! ```
//!
//! Reading Iceberg tables through the catalog with leased credentials is `scripts/nanook-smoke.py` (the dev stack and a real agent).
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use loamz_runner::{
    exec::Executor,
    nanook::{NanookExecutor, Settings, start},
    pool::{Pool, WorkerKey},
    work::Lease,
};

fn lease(sql: &str) -> Lease {
    serde_json::from_value(serde_json::json!({
        "run": {"id": "live", "kind": "sql", "org_id": "o", "target_id": "nanook-live-test", "workspace_id": "w",
                "spec": {"sql": sql, "limit": 10, "tables": []}},
        "token": "", "limits": {"memory_mb": 1024, "cpu_millis": 1000, "timeout_s": 90},
    }))
    .unwrap()
}

#[tokio::test]
#[ignore = "needs a Ray cluster and Polars Nanook credentials (LOAMZ_NANOOK_*)"]
async fn statements_run_on_a_nanook_cluster_on_ray() {
    let Some(settings) = Settings::from_vars(std::env::vars()).unwrap() else {
        panic!("LOAMZ_NANOOK_PROVIDER is not set");
    };
    let work = std::env::temp_dir().join(format!("loamz-nanook-live-{}", std::process::id()));
    let starts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = std::sync::Arc::clone(&starts);
    let executor = NanookExecutor {
        pool: Pool::new(100, Duration::from_mins(10)).with_grace(Duration::from_secs(30)),
        start: move |key: WorkerKey| {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let (settings, work) = (settings.clone(), work.clone());
            async move { start(&settings, &work, &key).await }
        },
    };
    for sql in ["SELECT 42 AS answer", "SELECT 40 + 2 AS answer"] {
        let report = executor
            .execute(&lease(sql), Box::pin(std::future::pending()))
            .await;
        assert_eq!(report.state, "succeeded", "{}", report.error);
        assert!(
            report.stdout.starts_with("ran on Polars Nanook"),
            "{}",
            report.stdout
        );
        let answer: serde_json::Value = serde_json::from_str(&report.result).unwrap();
        assert_eq!(answer["rows"], serde_json::json!([[42]]));
    }
    assert_eq!(
        starts.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the cluster stays warm"
    );
    // The second lock behind the server's parser: a statement that got past it still cannot read or write a file.
    for (sql, why) in [
        (
            "SELECT * FROM read_csv('/etc/passwd')",
            "reading files is disabled",
        ),
        (
            "SELECT * FROM read_parquet('/etc/passwd')",
            "reading files is disabled",
        ),
        (
            "SELECT * FROM read_ipc('/etc/passwd')",
            "reading files is disabled",
        ),
        (
            "SELECT * FROM read_json('/etc/passwd')",
            "reading files is disabled",
        ),
        (
            "COPY (SELECT 1 AS a) TO '/tmp/stolen.csv'",
            "writing files is disabled",
        ),
    ] {
        let refused = executor
            .execute(&lease(sql), Box::pin(std::future::pending()))
            .await;
        assert_eq!(refused.state, "failed", "{sql}");
        assert!(refused.error.contains(why), "{sql}: {}", refused.error);
    }
    assert_eq!(
        starts.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "a refused statement does not cost the helper"
    );
    // Closing the helper stops the cluster it started.
    executor
        .pool
        .invalidate(&WorkerKey {
            org_id: "o".into(),
            target_id: "nanook-live-test".into(),
        })
        .await;
    let _ = std::fs::remove_dir_all(
        std::env::temp_dir().join(format!("loamz-nanook-live-{}", std::process::id())),
    );
}
