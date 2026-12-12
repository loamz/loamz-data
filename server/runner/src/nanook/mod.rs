//! SQL statements on Polars Nanook. The agent keeps one Python helper (`nanook_sql.py`) per organization and compute target; the helper
//! keeps a Nanook compute warm and runs each statement on it with Polars SQL over the run's declared Iceberg tables, read with the
//! lease's read-only credentials. One JSON line in (`spec`, `storage`, `limits`), one [`Report`] line out; a statement that runs past its
//! time or is cancelled ends its helper (a new one reconnects to the same compute).
//!
//! Where Nanook runs is the agent's setting (`LOAMZ_NANOOK_PROVIDER`): `ray` (a cluster the helper starts on a Ray cluster), `kubernetes`
//! (an engine already running, addressed by its scheduler), `aws` or `serverless` (a compute Polars Cloud starts). Secrets are files.

use std::{
    future::Future,
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
};

use crate::{
    exec::{Executor, StopSignal, private_dir},
    pool::{Pool, Worker, WorkerKey},
    work::{Lease, Report},
};

/// The helper, written into the agent's own folder when a helper starts.
pub const HELPER: &str = include_str!("nanook_sql.py");

/// The most a report line may be.
const MAX_LINE: u64 = 4 << 20;

static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Ray,
    Kubernetes,
    Aws,
    Serverless,
}

impl Provider {
    fn parse(text: &str) -> Result<Self, String> {
        match text {
            "ray" => Ok(Self::Ray),
            "kubernetes" => Ok(Self::Kubernetes),
            "aws" => Ok(Self::Aws),
            "serverless" => Ok(Self::Serverless),
            _ => Err("LOAMZ_NANOOK_PROVIDER must be ray, kubernetes, aws or serverless".into()),
        }
    }
}

/// How to reach Nanook, from the agent's environment. Checked when the agent starts, so a mistake stops it at once.
#[derive(Clone, Debug)]
pub struct Settings {
    pub provider: Provider,
    /// The Python with `polars`, `polars-nanook` (and `polars-nanook-ray` for Ray) installed.
    pub python: PathBuf,
    /// How long a helper may take to have its compute ready (a cloud compute takes minutes).
    pub start_timeout: Duration,
    /// The helper's whole environment: the `LOAMZ_NANOOK_*` and `RAY_*` settings (file names, never secrets) and what Python needs.
    pub env: Vec<(String, String)>,
}

impl Settings {
    /// None: the agent has no `LOAMZ_NANOOK_PROVIDER`.
    ///
    /// # Errors
    /// A setting is missing or not valid, in words for whoever deploys the agent.
    pub fn from_vars(
        vars: impl IntoIterator<Item = (String, String)>,
    ) -> Result<Option<Self>, String> {
        let vars: std::collections::BTreeMap<String, String> = vars
            .into_iter()
            .filter(|(_, v)| !v.trim().is_empty())
            .collect();
        let Some(provider) = vars.get("LOAMZ_NANOOK_PROVIDER") else {
            return Ok(None);
        };
        let provider = Provider::parse(provider)?;
        let need = |name: &str| {
            vars.get(name)
                .cloned()
                .ok_or_else(|| format!("{name} is not set"))
        };
        let python = PathBuf::from(need("LOAMZ_NANOOK_PYTHON")?);
        if !python.is_file() {
            return Err(format!(
                "LOAMZ_NANOOK_PYTHON ({}) is not a file",
                python.display()
            ));
        }
        if provider == Provider::Kubernetes {
            let uri = need("LOAMZ_NANOOK_URI")?;
            if !uri.starts_with("http://") && !uri.starts_with("https://") {
                return Err("LOAMZ_NANOOK_URI must be the scheduler's http(s) address".into());
            }
        } else {
            need("LOAMZ_NANOOK_WORKSPACE")?;
            for name in [
                "LOAMZ_NANOOK_CLIENT_ID_FILE",
                "LOAMZ_NANOOK_CLIENT_SECRET_FILE",
            ] {
                if !Path::new(&need(name)?).is_file() {
                    return Err(format!("{name} does not name a file"));
                }
            }
        }
        let number = |name: &str| -> Result<(), String> {
            match vars.get(name) {
                Some(v) if !v.parse::<f64>().is_ok_and(|n| n > 0.0) => {
                    Err(format!("{name} must be a positive number"))
                }
                _ => Ok(()),
            }
        };
        for name in [
            "LOAMZ_NANOOK_WORKERS",
            "LOAMZ_NANOOK_CPUS",
            "LOAMZ_NANOOK_MEMORY_GB",
            "LOAMZ_NANOOK_IDLE_MINUTES",
        ] {
            number(name)?;
        }
        let start_timeout = match vars.get("LOAMZ_NANOOK_START_TIMEOUT_S") {
            Some(v) => v
                .parse::<u64>()
                .ok()
                .filter(|s| *s > 0)
                .ok_or("LOAMZ_NANOOK_START_TIMEOUT_S must be a whole number of seconds")?,
            None => 600,
        };
        let env = vars
            .iter()
            .filter(|(k, _)| {
                k.starts_with("LOAMZ_NANOOK_")
                    || k.starts_with("RAY_")
                    || matches!(
                        k.as_str(),
                        "PATH" | "HOME" | "LANG" | "LC_ALL" | "TMPDIR" | "USER"
                    )
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Ok(Some(Self {
            provider,
            python,
            start_timeout: Duration::from_secs(start_timeout),
            env,
        }))
    }
}

/// The name of the compute a target's helper uses: the same every time, so a new helper reconnects to it.
#[must_use]
pub fn cluster_name(key: &WorkerKey) -> String {
    let id: String = key
        .target_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(48)
        .collect();
    format!("loamz-{id}")
}

/// Starts a helper for `key` and waits until its compute is ready. Its folder (and the result files in it) goes with it.
///
/// # Errors
/// The helper could not be written or started, or its compute did not become ready.
pub async fn start(settings: &Settings, work: &Path, key: &WorkerKey) -> std::io::Result<Worker> {
    let root = work.join("nanook");
    private_dir(&root)?;
    let helper = root.join("nanook_sql.py");
    tokio::fs::write(&helper, HELPER).await?;
    let dir = root.join(format!(
        "w-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    private_dir(&dir.join("workspace"))?;
    let cluster = cluster_name(key);
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join(format!("{cluster}.log")))?;
    let mut command = Command::new(&settings.python);
    command
        .arg("-I")
        .arg(&helper)
        .arg(dir.join("workspace"))
        .arg(&cluster)
        .arg(root.join(format!("{cluster}.json")))
        .env_clear()
        .envs(settings.env.iter().map(|(k, v)| (k, v)))
        .stderr(log);
    match launch(command, settings.start_timeout).await {
        Ok(worker) => Ok(worker.with_directory(dir)),
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&dir).await;
            Err(e)
        }
    }
}

/// Spawns a helper and reads its first line: `{"ready": true}`, or `{"ready": false, "error": …}`.
///
/// # Errors
/// It could not be started, said it is not ready, or said nothing within `timeout`.
pub async fn launch(mut command: Command, timeout: Duration) -> std::io::Result<Worker> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn()?;
    let output = child
        .stdout
        .as_mut()
        .ok_or_else(|| std::io::Error::other("the helper has no output"))?;
    // One byte at a time: nothing after the first line may be taken from the pipe here.
    let first = async {
        let mut line = Vec::new();
        let mut byte = [0_u8; 1];
        while line.len() < 65_536 {
            if output.read(&mut byte).await? == 0 {
                break;
            }
            if byte[0] == b'\n' {
                return Ok(line);
            }
            line.push(byte[0]);
        }
        Err(std::io::Error::other(
            "the helper ended before its compute was ready",
        ))
    };
    let line = tokio::time::timeout(timeout, first)
        .await
        .map_err(|_| std::io::Error::other("its compute was not ready in time"))??;
    let said: serde_json::Value = serde_json::from_slice(&line)
        .map_err(|_| std::io::Error::other("the helper said something unexpected"))?;
    if said["ready"] != true {
        return Err(std::io::Error::other(
            said["error"]
                .as_str()
                .unwrap_or("its compute did not start")
                .chars()
                .take(300)
                .collect::<String>(),
        ));
    }
    Ok(Worker::new(child, None))
}

/// Runs each SQL statement on the helper of its organization and target, starting it when there is none.
pub struct NanookExecutor<F> {
    pub pool: Pool,
    pub start: F,
}

impl<F, Fut> Executor for NanookExecutor<F>
where
    F: Fn(WorkerKey) -> Fut + Send + Sync,
    Fut: Future<Output = std::io::Result<Worker>> + Send,
{
    async fn execute(&self, lease: &Lease, mut stop: StopSignal) -> Report {
        if lease.run.kind != "sql" {
            return Report::failed("Nanook runs SQL statements only");
        }
        if lease.run.spec["target_table"].is_object() {
            return Report::failed(
                "writing a table from a statement is not supported on Nanook yet",
            );
        }
        let key = WorkerKey {
            org_id: lease.run.org_id.clone(),
            target_id: lease.run.target_id.clone(),
        };
        let acquired = tokio::select! {
            worker = self.pool.acquire(key.clone(), || (self.start)(key.clone())) => worker,
            () = &mut stop => return ended("cancelled"),
        };
        let mut worker = match acquired {
            Ok(worker) => worker,
            Err(e) => return Report::failed(format!("Nanook could not start: {e}")),
        };
        let request = serde_json::json!({
            "spec": lease.run.spec,
            "storage": lease.storage,
            "limits": {"memory_mb": lease.limits.memory_mb, "cpu_millis": lease.limits.cpu_millis},
        });
        let began = std::time::Instant::now();
        let work = async {
            let mut line = serde_json::to_vec(&request).map_err(|_| ())?;
            line.push(b'\n');
            let input = worker.child.stdin.as_mut().ok_or(())?;
            input.write_all(&line).await.map_err(|_| ())?;
            input.flush().await.map_err(|_| ())?;
            let output = worker.child.stdout.as_mut().ok_or(())?;
            let mut reader = BufReader::new(output.take(MAX_LINE + 1));
            let mut response = Vec::new();
            reader
                .read_until(b'\n', &mut response)
                .await
                .map_err(|_| ())?;
            if response.len() as u64 > MAX_LINE || !response.ends_with(b"\n") {
                return Err(());
            }
            serde_json::from_slice::<Report>(&response).map_err(|_| ())
        };
        let outcome = tokio::select! {
            result = tokio::time::timeout(Duration::from_secs(lease.limits.timeout_s), work) => result.map_err(|_| "timed_out"),
            () = &mut stop => Err("cancelled"),
        };
        tracing::info!(
            run = lease.run.id,
            ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX),
            "nanook statement"
        );
        match outcome {
            Ok(Ok(report)) => {
                let report = with_export(&worker, lease, report).await;
                worker.completed();
                report
            }
            outcome => {
                // Whatever the helper was doing is abandoned with it; the next statement starts a new one.
                drop(worker);
                self.pool.invalidate(&key).await;
                match outcome {
                    Err(state) => ended(state),
                    _ => Report::failed("the Nanook helper failed"),
                }
            }
        }
    }
}

/// A whole result asked for as a file is moved out of the helper's folder now, while the helper is still ours.
async fn with_export(worker: &Worker, lease: &Lease, mut report: Report) -> Report {
    if report.state == "succeeded" && lease.run.spec["export"] == true {
        let extension = if lease.run.spec["export_format"] == "parquet" {
            "parquet"
        } else {
            "arrow"
        };
        match worker.take_export(&lease.run.id, extension).await {
            Some(path) => report.file = Some(path),
            None => report = Report::failed("the statement produced no result file"),
        }
    }
    report
}

fn ended(state: &str) -> Report {
    let mut report = Report::failed(if state == "cancelled" {
        "the SQL run was cancelled"
    } else {
        "the SQL run timed out"
    });
    state.clone_into(&mut report.state);
    report
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use super::*;

    fn lease(sql: &str, timeout_s: u64) -> Lease {
        serde_json::from_value(serde_json::json!({
            "run": {"id": "r1", "kind": "sql", "org_id": "o", "target_id": "t", "workspace_id": "w",
                    "spec": {"sql": sql, "limit": 5, "tables": []}},
            "token": "", "limits": {"memory_mb": 512, "cpu_millis": 1000, "timeout_s": timeout_s},
        }))
        .unwrap()
    }

    /// A helper that says it is ready, then answers each line as `script` says (`$line` is the request).
    fn fake(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args([
            "-c",
            &format!("echo '{{\"ready\": true}}'; while IFS= read -r line; do {script}; done"),
        ]);
        command
    }

    const ANSWER: &str = r#"printf '%s\n' '{"state":"succeeded","exit_code":0,"stdout":"ran on fake","stderr":"","result":"{\"rows\":[[42]]}","error":""}'"#;

    type Starting = std::pin::Pin<Box<dyn Future<Output = std::io::Result<Worker>> + Send>>;

    fn executor(
        script: &'static str,
        starts: Arc<AtomicUsize>,
    ) -> NanookExecutor<impl Fn(WorkerKey) -> Starting + Send + Sync> {
        NanookExecutor {
            pool: Pool::new(100, Duration::from_mins(1)),
            start: move |_key: WorkerKey| {
                starts.fetch_add(1, Ordering::SeqCst);
                Box::pin(launch(fake(script), Duration::from_secs(5))) as Starting
            },
        }
    }

    #[tokio::test]
    async fn one_helper_answers_every_statement_of_a_target() {
        let starts = Arc::new(AtomicUsize::new(0));
        let executor = executor(ANSWER, Arc::clone(&starts));
        for _ in 0..3 {
            let report = executor
                .execute(&lease("SELECT 42", 5), Box::pin(std::future::pending()))
                .await;
            assert_eq!(report.state, "succeeded", "{}", report.error);
            assert_eq!(report.result, r#"{"rows":[[42]]}"#);
            assert_eq!(report.stdout, "ran on fake");
        }
        assert_eq!(starts.load(Ordering::SeqCst), 1, "the helper is kept warm");
    }

    #[tokio::test]
    async fn a_statement_past_its_time_ends_its_helper() {
        let starts = Arc::new(AtomicUsize::new(0));
        let executor = executor("sleep 30", Arc::clone(&starts));
        let began = std::time::Instant::now();
        let report = executor
            .execute(&lease("SELECT 1", 1), Box::pin(std::future::pending()))
            .await;
        assert_eq!(report.state, "timed_out");
        assert!(began.elapsed() < Duration::from_secs(10));
        let report = executor
            .execute(&lease("SELECT 1", 1), Box::pin(std::future::pending()))
            .await;
        assert_eq!(report.state, "timed_out");
        assert_eq!(
            starts.load(Ordering::SeqCst),
            2,
            "a new helper after the first was ended"
        );
    }

    #[tokio::test]
    async fn a_cancelled_statement_stops_at_once() {
        let executor = executor("sleep 30", Arc::new(AtomicUsize::new(0)));
        let report = executor
            .execute(
                &lease("SELECT 1", 60),
                Box::pin(tokio::time::sleep(Duration::from_millis(200))),
            )
            .await;
        assert_eq!(report.state, "cancelled");
        assert_eq!(report.error, "the SQL run was cancelled");
    }

    #[tokio::test]
    async fn a_helper_that_says_nonsense_is_replaced() {
        let starts = Arc::new(AtomicUsize::new(0));
        let executor = executor("echo nonsense", Arc::clone(&starts));
        for _ in 0..2 {
            let report = executor
                .execute(&lease("SELECT 1", 5), Box::pin(std::future::pending()))
                .await;
            assert_eq!(
                (report.state.as_str(), report.error.as_str()),
                ("failed", "the Nanook helper failed")
            );
        }
        assert_eq!(starts.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn only_reading_statements_run() {
        let executor = executor(ANSWER, Arc::new(AtomicUsize::new(0)));
        let mut job = lease("SELECT 1", 5);
        job.run.kind = "job".into();
        let report = executor
            .execute(&job, Box::pin(std::future::pending()))
            .await;
        assert_eq!(report.error, "Nanook runs SQL statements only");
        let mut write = lease("CREATE TABLE a.b.c AS SELECT 1", 5);
        write.run.spec["target_table"] = serde_json::json!({"id": "x", "name": "a.b.c"});
        let report = executor
            .execute(&write, Box::pin(std::future::pending()))
            .await;
        assert!(report.error.contains("not supported"), "{}", report.error);
    }

    #[tokio::test]
    async fn a_compute_that_does_not_start_says_why() {
        let mut refused = Command::new("sh");
        refused.args([
            "-c",
            r#"echo '{"ready": false, "error": "the Nanook workspace was not found"}'"#,
        ]);
        let e = launch(refused, Duration::from_secs(5)).await.err().unwrap();
        assert_eq!(e.to_string(), "the Nanook workspace was not found");
        let mut silent = Command::new("sleep");
        silent.arg("30");
        let e = launch(silent, Duration::from_millis(200))
            .await
            .err()
            .unwrap();
        assert_eq!(e.to_string(), "its compute was not ready in time");
        let mut gone = Command::new("true");
        gone.arg("x");
        let e = launch(gone, Duration::from_secs(5)).await.err().unwrap();
        assert_eq!(
            e.to_string(),
            "the helper ended before its compute was ready"
        );
    }

    fn vars(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn settings_are_checked_and_only_nanook_ones_reach_the_helper() {
        assert!(
            Settings::from_vars(vars(&[("PATH", "/bin")]))
                .unwrap()
                .is_none()
        );
        let python = std::env::current_exe().unwrap();
        let file = python.to_str().unwrap();
        let base = [
            ("LOAMZ_NANOOK_PROVIDER", "ray"),
            ("LOAMZ_NANOOK_PYTHON", file),
            ("LOAMZ_NANOOK_WORKSPACE", "Loamz"),
            ("LOAMZ_NANOOK_CLIENT_ID_FILE", file),
            ("LOAMZ_NANOOK_CLIENT_SECRET_FILE", file),
            ("LOAMZ_NANOOK_RAY_ADDRESS", "127.0.0.1:6379"),
            ("LOAMZ_AGENT_SECRET_FILE", "/secret"),
            ("RAY_ADDRESS", "auto"),
            ("PATH", "/bin"),
        ];
        let s = Settings::from_vars(vars(&base)).unwrap().unwrap();
        assert_eq!(
            (s.provider, s.start_timeout),
            (Provider::Ray, Duration::from_mins(10))
        );
        let names: Vec<&str> = s.env.iter().map(|(k, _)| k.as_str()).collect();
        assert!(
            names.contains(&"LOAMZ_NANOOK_RAY_ADDRESS")
                && names.contains(&"RAY_ADDRESS")
                && names.contains(&"PATH")
        );
        assert!(
            !names.contains(&"LOAMZ_AGENT_SECRET_FILE"),
            "the agent's own secret stays with the agent"
        );
        for (name, value, why) in [
            ("LOAMZ_NANOOK_PROVIDER", "duckdb", "must be ray"),
            ("LOAMZ_NANOOK_PYTHON", "/nowhere/python", "is not a file"),
            (
                "LOAMZ_NANOOK_CLIENT_SECRET_FILE",
                "/nowhere",
                "does not name a file",
            ),
            ("LOAMZ_NANOOK_WORKERS", "-1", "positive number"),
            ("LOAMZ_NANOOK_START_TIMEOUT_S", "soon", "whole number"),
        ] {
            let mut changed = base.to_vec();
            changed.retain(|(k, _)| *k != name);
            changed.push((name, value));
            let e = Settings::from_vars(vars(&changed)).unwrap_err();
            assert!(e.contains(why), "{name}: {e}");
        }
        let kubernetes = [
            ("LOAMZ_NANOOK_PROVIDER", "kubernetes"),
            ("LOAMZ_NANOOK_PYTHON", file),
        ];
        assert!(
            Settings::from_vars(vars(&kubernetes))
                .unwrap_err()
                .contains("LOAMZ_NANOOK_URI")
        );
        let mut kubernetes = kubernetes.to_vec();
        kubernetes.push(("LOAMZ_NANOOK_URI", "http://scheduler:5051"));
        assert_eq!(
            Settings::from_vars(vars(&kubernetes))
                .unwrap()
                .unwrap()
                .provider,
            Provider::Kubernetes
        );
    }

    #[test]
    fn a_target_keeps_one_compute_name() {
        let key = |t: &str| WorkerKey {
            org_id: "o".into(),
            target_id: t.into(),
        };
        assert_eq!(cluster_name(&key("9b1f-77")), "loamz-9b1f-77");
        assert_eq!(cluster_name(&key("a/../b c")), "loamz-abc");
    }
}
