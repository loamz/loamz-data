//! A serve run: a model server that lives until the Data server cancels it.
//!
//! The run's model files are downloaded into a folder of its own (`files`), mounted read-only into a gVisor sandbox with no network,
//! and `mlflow models serve` is started there by a small forwarder (`sandbox/loamz_serve.py`). The forwarder connects out to a private
//! socket this runner listens on (`link`), so the runner can reach the scorer's loopback. When the scorer answers `GET /ping` the run
//! is ready (the heartbeat says so), and the relay (`relay`) carries scoring calls between the Data server and the model.
//!
//! The run ends when it is cancelled (the heartbeat's answer), or when the sandbox ends on its own: then it is reported as failed,
//! with the tail of what it printed.

pub mod files;
pub mod link;
pub mod relay;

use std::{
    collections::VecDeque,
    future::Future,
    os::unix::fs::{PermissionsExt, chown},
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tokio::{io::AsyncReadExt, sync::watch};

use crate::{
    check::verify,
    exec::{prepare_workspace, private_dir},
    spec::{Sandbox, User, oci_config, scrub},
    work::{Lease, Machine, Report},
};

/// What runs inside the sandbox: starts the scorer and answers the runner's calls.
pub const LOAMZ_SERVE: &str = include_str!("../sandbox/loamz_serve.py");

/// How long a model may take to load and answer its first ping.
const START_LIMIT: Duration = Duration::from_mins(5);
/// How much of each stream is kept for the report: the server keeps at most 64 KiB of each.
const TAIL: usize = 24 << 10;

/// The last bytes a stream printed.
#[derive(Clone, Default)]
struct Tail(Arc<Mutex<VecDeque<u8>>>);

impl Tail {
    fn collect(
        &self,
        mut stream: impl AsyncReadExt + Unpin + Send + 'static,
    ) -> tokio::task::JoinHandle<()> {
        let tail = self.clone();
        tokio::spawn(async move {
            let mut buffer = [0_u8; 8192];
            while let Ok(n) = stream.read(&mut buffer).await {
                if n == 0 {
                    break;
                }
                if let Ok(mut kept) = tail.0.lock() {
                    kept.extend(&buffer[..n]);
                    let extra = kept.len().saturating_sub(TAIL);
                    kept.drain(..extra);
                }
            }
        })
    }

    fn text(&self, secrets: &[(String, String)]) -> String {
        let bytes: Vec<u8> = self
            .0
            .lock()
            .map(|kept| kept.iter().copied().collect())
            .unwrap_or_default();
        scrub(&String::from_utf8_lossy(&bytes), secrets)
    }
}

/// Runs a serve run to its end and says how it ended. The run's folder is removed afterwards. `ready` is set when the scorer answers.
pub async fn execute(
    lease: &Lease,
    machine: &Machine,
    data_url: &str,
    agent_secret: &str,
    ready: watch::Sender<bool>,
    stop: impl Future<Output = ()>,
) -> Report {
    let dir = machine.work.join(&lease.run.id);
    let report = match go(lease, machine, data_url, agent_secret, &dir, ready, stop).await {
        Ok(report) => report,
        Err(why) => Report::failed(why),
    };
    let _ = tokio::fs::remove_dir_all(&dir).await;
    report
}

/// A folder only the sandbox's user may enter (and the agent, which made it).
fn private_for(dir: &Path, user: User) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    if user == User::Nobody {
        chown(dir, Some(user.uid()), Some(user.uid()))?;
    }
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

async fn wait_ready(link: &link::Link) -> Result<(), String> {
    let until = Instant::now() + START_LIMIT;
    loop {
        if link.connected() > 0 && link.ping().await {
            return Ok(());
        }
        if Instant::now() >= until {
            return Err("the model server did not answer within five minutes".into());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

#[allow(clippy::too_many_lines)]
async fn go(
    lease: &Lease,
    machine: &Machine,
    data_url: &str,
    agent_secret: &str,
    dir: &Path,
    ready: watch::Sender<bool>,
    stop: impl Future<Output = ()>,
) -> Result<Report, String> {
    let io = |e: std::io::Error| e.to_string();
    let rootfs = machine
        .serving_rootfs
        .as_ref()
        .ok_or("this machine has no serving root filesystem (LOAMZ_SERVING_ROOTFS)")?;
    let user = if machine.gvisor.rootless {
        User::MappedRoot
    } else {
        User::Nobody
    };
    private_dir(&machine.work).map_err(io)?;
    // Nothing of an earlier run of this name is kept: the model's folder is made new.
    let _ = tokio::fs::remove_dir_all(dir).await;
    private_dir(dir).map_err(io)?;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_mins(5))
        .build()
        .map_err(|e| e.to_string())?;

    // The model's files, from the server, into a folder this run owns.
    let model = dir.join("model");
    let count = files::Files {
        http: http.clone(),
        base: data_url.to_owned(),
        run: lease.run.id.clone(),
        secret: agent_secret.to_owned(),
    }
    .fetch(&model)
    .await?;
    tracing::info!(run = lease.run.id, files = count, "model files ready");

    let job = dir.join("job");
    tokio::fs::create_dir_all(&job).await.map_err(io)?;
    tokio::fs::write(job.join("loamz_serve.py"), LOAMZ_SERVE)
        .await
        .map_err(io)?;
    let relay_dir = dir.join("relay");
    private_for(&relay_dir, user).map_err(io)?;
    let socket = relay_dir.join("relay.sock");
    let link = Arc::new(link::Link::listen(&socket).map_err(io)?);
    if user == User::Nobody {
        chown(&socket, Some(user.uid()), Some(user.uid())).map_err(io)?;
    }
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).map_err(io)?;

    let workspace = dir.join("workspace");
    prepare_workspace(&workspace, user).map_err(io)?;
    let secrets: Vec<(String, String)> = lease.secrets.clone().into_iter().collect();
    let sandbox = Sandbox {
        rootfs: rootfs.clone(),
        inputs: vec![
            ("job".into(), job),
            ("model".into(), model),
            ("relay".into(), relay_dir),
        ],
        python_path: vec![],
        secrets: secrets.clone(),
        workspace,
        function_workspace: false,
        args: vec!["python3".into(), "/inputs/job/loamz_serve.py".into()],
        memory_bytes: lease.limits.memory_mb << 20,
        pids_max: 256,
        cpu_millis: lease.limits.cpu_millis,
        user,
    };
    let config = oci_config(&sandbox)?;
    verify(&config, user)
        .map_err(|why| format!("the sandbox config is missing promises: {}", why.join("; ")))?;
    let bundle = dir.join("bundle");
    tokio::fs::create_dir_all(&bundle).await.map_err(io)?;
    tokio::fs::write(bundle.join("config.json"), config.to_string())
        .await
        .map_err(io)?;

    // A container of this name left by an agent that died is removed first.
    let (_, stale) = machine.gvisor.worker_commands(&bundle, &lease.run.id);
    let mut stale = stale;
    let _ = stale
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
    let (mut command, clean) = machine.gvisor.worker_commands(&bundle, &lease.run.id);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .map_err(|e| format!("could not start the sandbox: {e}"))?;
    let (out, err) = (Tail::default(), Tail::default());
    let readers = [
        child.stdout.take().map(|s| out.collect(s)),
        child.stderr.take().map(|s| err.collect(s)),
    ];

    let server = relay::Server::new(http, data_url, &lease.run.id, agent_secret);
    let serving = async {
        if let Err(why) = wait_ready(&link).await {
            return why;
        }
        let _ = ready.send(true);
        tracing::info!(run = lease.run.id, "model server ready");
        server.relay(Arc::clone(&link)).await;
        "the relay stopped".to_owned()
    };
    tokio::pin!(serving);
    tokio::pin!(stop);
    let (cancelled, why, exit_code) = tokio::select! {
        status = child.wait() => {
            let code = status.ok().and_then(|s| s.code());
            (false, format!("the model server stopped (exit {})", code.map_or("by a signal".into(), |c| c.to_string())), code)
        }
        () = &mut stop => (true, String::new(), None),
        why = &mut serving => (false, why, None),
    };
    let _ = child.kill().await;
    let mut clean = clean;
    let _ = clean
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
    for reader in readers.into_iter().flatten() {
        let _ = tokio::time::timeout(Duration::from_secs(2), reader).await;
    }
    Ok(Report {
        state: if cancelled { "cancelled" } else { "failed" }.into(),
        exit_code: exit_code.map_or(-1, i64::from),
        stdout: out.text(&secrets),
        stderr: err.text(&secrets),
        error: why,
        ..Report::default()
    })
}
