//! The compute agent: a machine's connection to a Data server. It connects out (it never accepts connections), asks for work, runs it
//! one piece at a time, and tells the server how it went. It is given a secret when the machine is attached; it holds nothing else.

use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;

use crate::{
    exec::{Executor, WarmExecutor},
    nanook::NanookExecutor,
    pool::Pool,
    work::{Lease, Machine, Report, execute, upload_result},
};

#[derive(Clone)]
pub struct Agent {
    pub data_url: String,
    pub secret: String,
    pub machine: Machine,
    /// Where SQL statements run: Polars Nanook, when the agent is given its settings.
    pub nanook: Option<crate::nanook::Settings>,
}

impl Agent {
    fn url(&self, path: &str) -> String {
        format!("{}/api/v1/agent{path}", self.data_url.trim_end_matches('/'))
    }

    /// Asks for work, and does it, until the process is stopped. Trouble reaching the server is waited out, never fatal.
    pub async fn serve(&self) {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(45))
            .build()
            .unwrap_or_default();
        if let Some(settings) = self.nanook.clone() {
            let work = self.machine.work.clone();
            // One helper per target for the agent's life: the compute stays warm, and Nanook's own idle timeout stops a cloud one.
            let nanook = NanookExecutor {
                pool: Pool::new(100_000, Duration::from_hours(24))
                    .with_grace(Duration::from_secs(15)),
                start: move |key: crate::pool::WorkerKey| {
                    let (settings, work) = (settings.clone(), work.clone());
                    async move { crate::nanook::start(&settings, &work, &key).await }
                },
            };
            return self.work(&http, &nanook).await;
        }
        let machine = self.machine.clone();
        let binary = std::env::var_os("LOAMZ_WORKER_BIN")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::current_exe()
                    .ok()
                    .map(|p| p.with_file_name("loamz-worker"))
            });
        let warm = WarmExecutor {
            pool: Pool::new(100, Duration::from_mins(5)),
            start: move |_key: crate::pool::WorkerKey, limits: crate::work::Limits| {
                let machine = machine.clone();
                let binary = binary.clone();
                async move {
                    let binary = binary.ok_or_else(|| {
                        std::io::Error::other("the SQL worker path is unavailable")
                    })?;
                    crate::worker_sandbox::start(&machine, limits, &binary).await
                }
            },
        };
        self.work(&http, &warm).await;
    }

    /// Leases work and does it, statements on `sql`, forever.
    async fn work<E: Executor>(&self, http: &reqwest::Client, sql: &E) {
        loop {
            match self.lease(http).await {
                // A model server lives until it is cancelled: it must not hold up the other work this machine is given.
                Ok(Some(lease)) if lease.run.kind == "serve" => {
                    let (agent, http) = (self.clone(), http.clone());
                    tokio::spawn(async move { agent.run_serve(&http, lease).await });
                }
                Ok(Some(lease)) => self.run_one(http, lease, sql).await,
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(error = e, "could not ask for work");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    }

    async fn lease(&self, http: &reqwest::Client) -> Result<Option<Lease>, String> {
        let r = http
            .post(self.url("/lease"))
            .bearer_auth(&self.secret)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        match r.status().as_u16() {
            200 => Ok(Some(r.json().await.map_err(|e| format!("the server's work is not readable: {e}"))?)),
            204 => Ok(None),
            401 => Err("the server does not know this agent's secret (was the compute removed, or given a new one?)".into()),
            s => Err(format!("the server answered {s}")),
        }
    }

    async fn run_one<E: Executor>(&self, http: &reqwest::Client, lease: Lease, warm: &E) {
        let id = lease.run.id.clone();
        tracing::info!(run = id, kind = lease.run.kind, "starting");
        // While it works, keep telling the server so; the answer says whether the person has cancelled it.
        let (stop_tx, stop_rx) = watch::channel(false);
        // Only a model server is ever ready: the sender stays here so the heartbeat has nothing to wait for.
        let (_never_ready, ready_rx) = watch::channel(false);
        let beat = self.heartbeats(http, &id, stop_tx, ready_rx);
        let stop = wait_for_stop(stop_rx);
        let mut report =
            if lease.run.spec["function_id"].is_string() && self.machine.gvisor.rootless {
                crate::work::Report::failed(
                    "functions require compute that enforces memory and process limits",
                )
            } else if lease.run.kind == "sql" {
                warm.execute(&lease, Box::pin(stop)).await
            } else {
                execute(&lease, &self.machine, &self.data_url, stop).await
            };
        // A whole result goes to the bucket the data is in, before the report says the run is done; if it cannot be put there, the run
        // has failed. The Data server never carries it.
        if let Some(path) = report.file.take() {
            let put = match &lease.storage {
                Some(storage) => upload_result(storage, &path).await,
                None => Err("the lease has no storage".into()),
            };
            if let Err(e) = put {
                report = Report::failed(format!("the result could not be stored: {e}"));
            }
            let _ = tokio::fs::remove_file(&path).await;
        }
        beat.abort();
        tracing::info!(run = id, state = report.state, "finished");
        self.report(http, &id, &report).await;
    }

    /// A model server's run: it says when the model answers, and ends when it is cancelled or the sandbox ends on its own.
    async fn run_serve(&self, http: &reqwest::Client, lease: Lease) {
        let id = lease.run.id.clone();
        tracing::info!(run = id, kind = lease.run.kind, "starting");
        let (stop_tx, stop_rx) = watch::channel(false);
        let (ready_tx, ready_rx) = watch::channel(false);
        let beat = self.heartbeats(http, &id, stop_tx, ready_rx);
        let report = crate::serve::execute(
            &lease,
            &self.machine,
            &self.data_url,
            &self.secret,
            ready_tx,
            wait_for_stop(stop_rx),
        )
        .await;
        beat.abort();
        tracing::info!(run = id, state = report.state, "finished");
        self.report(http, &id, &report).await;
    }

    /// Tells the server every fifteen seconds that the run is alive, and at once when a model server becomes ready. The answer says
    /// whether the run was cancelled, which is sent on `stop`.
    fn heartbeats(
        &self,
        http: &reqwest::Client,
        id: &str,
        stop: watch::Sender<bool>,
        mut ready: watch::Receiver<bool>,
    ) -> tokio::task::JoinHandle<()> {
        let (http, url, secret) = (
            http.clone(),
            self.url(&format!("/runs/{id}/heartbeat")),
            self.secret.clone(),
        );
        tokio::spawn(async move {
            let mut watching = true;
            loop {
                // A ready signal beats at once; a closed one is not waited on again.
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_secs(15)) => {}
                    changed = ready.changed(), if watching => watching = changed.is_ok(),
                }
                let url = if *ready.borrow() {
                    format!("{url}?ready=true")
                } else {
                    url.clone()
                };
                let stopped = match http.post(&url).bearer_auth(&secret).send().await {
                    Ok(r) if r.status().is_success() => {
                        r.json::<Value>().await.is_ok_and(|v| v["cancel"] == true)
                    }
                    // Not ours any more (the server gave up on us): stop.
                    Ok(r) => r.status().as_u16() == 404,
                    Err(_) => false,
                };
                if stopped {
                    let _ = stop.send(true);
                }
            }
        })
    }

    /// Says how a run ended. Tries a few times: the server is waiting for it.
    async fn report(&self, http: &reqwest::Client, id: &str, report: &Report) {
        for attempt in 1..=5 {
            match http
                .post(self.url(&format!("/runs/{id}/complete")))
                .bearer_auth(&self.secret)
                .json(report)
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => return,
                // The server has already ended it (we were too slow): there is nothing more to say.
                Ok(r) if r.status().as_u16() == 409 || r.status().as_u16() == 404 => return,
                Ok(r) => tracing::warn!(
                    run = id,
                    attempt,
                    status = r.status().as_u16(),
                    "could not report"
                ),
                Err(e) => tracing::warn!(run = id, attempt, error = %e, "could not report"),
            }
            tokio::time::sleep(Duration::from_secs(2 * attempt)).await;
        }
    }
}

async fn wait_for_stop(mut stop: watch::Receiver<bool>) {
    let _ = stop.wait_for(|stopped| *stopped).await;
}
