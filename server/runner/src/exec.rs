//! Starts a process, waits for it, and kills it hard when time is up. The sandbox backend is only a different command:
//! `runsc` for gVisor, or `bwrap` for trusted internal use.

use std::{process::Stdio, time::Duration};

use tokio::{io::AsyncReadExt, process::Command};

/// A cancellation signal for one leased run.
pub type StopSignal = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>;

/// Takes a leased run and says how it ended: jobs in a one-shot gVisor sandbox, SQL statements on Polars Nanook (`crate::nanook`).
pub trait Executor {
    fn execute(
        &self,
        lease: &crate::work::Lease,
        stop: StopSignal,
    ) -> impl std::future::Future<Output = crate::work::Report> + Send;
}

/// Runs jobs in their existing one-shot gVisor sandbox.
pub struct SandboxExecutor {
    pub machine: crate::work::Machine,
    pub data_url: String,
}

impl Executor for SandboxExecutor {
    async fn execute(&self, lease: &crate::work::Lease, stop: StopSignal) -> crate::work::Report {
        crate::work::execute(lease, &self.machine, &self.data_url, stop).await
    }
}

#[derive(Debug)]
pub struct Outcome {
    /// `None` if it was killed.
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    /// Stopped because the caller asked (the person cancelled the run).
    pub cancelled: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// How much of each output stream is kept. A program that prints forever cannot fill the server's memory.
pub const OUTPUT_LIMIT: u64 = 1 << 20;

/// Runs `cmd`. It is killed (SIGKILL, no chance to ignore it) after `timeout`, or as soon as `stop` finishes. `cleanup` runs after a
/// kill, for a runtime that must be told to remove its container (`runsc delete --force`).
///
/// # Errors
/// The process could not be started.
pub async fn run(
    cmd: Command,
    timeout: Duration,
    stop: impl std::future::Future<Output = ()>,
    cleanup: Option<Command>,
) -> std::io::Result<Outcome> {
    let mut outcome = run_with_limit(cmd, timeout, stop, cleanup, OUTPUT_LIMIT).await?;
    outcome
        .stdout
        .truncate(usize::try_from(OUTPUT_LIMIT).unwrap_or(usize::MAX));
    Ok(outcome)
}

/// Run a command while capturing at most `output_limit + 1` bytes of stdout.
pub async fn run_with_limit(
    mut cmd: Command,
    timeout: Duration,
    stop: impl std::future::Future<Output = ()>,
    cleanup: Option<Command>,
    output_limit: u64,
) -> std::io::Result<Outcome> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd.spawn()?;
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let read = async {
        let mut a = Vec::new();
        let mut b = Vec::new();
        let _ = tokio::join!(
            async {
                if let Some(o) = out.as_mut() {
                    let _ = (&mut *o).take(output_limit + 1).read_to_end(&mut a).await;
                    let _ = tokio::io::copy(o, &mut tokio::io::sink()).await;
                }
            },
            async {
                if let Some(e) = err.as_mut() {
                    let _ = e.take(OUTPUT_LIMIT).read_to_end(&mut b).await;
                }
            }
        );
        (a, b)
    };
    let work = async {
        let (a, b) = read.await;
        let status = child.wait().await?;
        Ok::<_, std::io::Error>((status, a, b))
    };
    let mut cancelled = false;
    let finished = tokio::select! {
        done = tokio::time::timeout(timeout, work) => done.ok(),
        () = stop => { cancelled = true; None }
    };
    if let Some(done) = finished {
        let (status, stdout, stderr) = done?;
        return Ok(Outcome {
            exit_code: status.code(),
            timed_out: false,
            cancelled: false,
            stdout,
            stderr,
        });
    }
    // `work` borrowed the child; it is dropped now, so the child can be killed and reaped.
    let _ = child.kill().await;
    if let Some(mut c) = cleanup {
        let _ = c
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    Ok(Outcome {
        exit_code: None,
        timed_out: !cancelled,
        cancelled,
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

/// How to start gVisor. `state` is where `runsc` keeps its container records.
#[derive(Clone, Debug)]
pub struct Gvisor {
    pub runsc: std::path::PathBuf,
    pub state: std::path::PathBuf,
    /// Without root (a laptop, CI): runsc cannot make its own cgroup, so memory and process limits are not enforced.
    /// The runner reports that to the caller instead of pretending.
    pub rootless: bool,
    /// `systrap` (the default, fastest without KVM) or `ptrace`, for kernels where systrap cannot start (WSL2).
    pub platform: String,
}

impl Gvisor {
    fn base(&self) -> Command {
        let mut c = Command::new(&self.runsc);
        c.arg("--network=none")
            .arg(format!("--platform={}", self.platform))
            .arg("--root")
            .arg(&self.state);
        if self.rootless {
            c.args(["--rootless", "--ignore-cgroups"]);
        }
        c
    }

    /// The command that runs a bundle, and the one that removes its container after a kill. `id` names the container.
    #[must_use]
    pub fn commands(&self, bundle: &std::path::Path, id: &str) -> (Command, Command) {
        let mut run = self.base();
        run.arg("run").arg("--bundle").arg(bundle).arg(id);
        let mut clean = self.base();
        clean.args(["delete", "--force"]).arg(id);
        (run, clean)
    }

    /// A sandbox with no network that may open the Unix sockets mounted into it (a job's doors, a model server's relay).
    #[must_use]
    pub fn socket_commands(&self, bundle: &std::path::Path, id: &str) -> (Command, Command) {
        let mut run = self.base();
        run.arg("--host-uds=open")
            .arg("run")
            .arg("--bundle")
            .arg(bundle)
            .arg(id);
        let mut clean = self.base();
        clean.args(["delete", "--force"]).arg(id);
        (run, clean)
    }
}

/// Makes the workspace somewhere the sandbox's user can write its output, and nothing else can: owned by that user, and closed to
/// everyone else. `Nobody` needs the agent to be root (to hand the folder over); `MappedRoot` is the agent's own user already.
///
/// # Errors
/// The folder could not be created or prepared.
pub fn prepare_workspace(path: &std::path::Path, user: crate::spec::User) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path)?;
    if user == crate::spec::User::Nobody {
        std::os::unix::fs::chown(path, Some(user.uid()), Some(user.uid()))?;
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

/// Hands a door's folder and the sockets in it to the sandbox's user, closed to everyone else. Connecting to a socket needs write
/// permission on it, so without this a root agent's door cannot be reached from a `Nobody` sandbox.
///
/// # Errors
/// The folder or a socket could not be handed over.
pub fn hand_to_sandbox(dir: &std::path::Path, user: crate::spec::User) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    for entry in std::fs::read_dir(dir)? {
        let socket = entry?.path();
        if user == crate::spec::User::Nobody {
            std::os::unix::fs::chown(&socket, Some(user.uid()), Some(user.uid()))?;
        }
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
    }
    prepare_workspace(dir, user)
}

/// A folder only the current user can enter.
///
/// # Errors
/// The folder could not be created.
pub fn private_dir(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

/// Whether this process is root (the only way gVisor can hold a run to its memory and process limits).
#[must_use]
pub fn is_root() -> bool {
    std::fs::metadata("/proc/self").is_ok_and(|m| std::os::unix::fs::MetadataExt::uid(&m) == 0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_finished_program_returns_its_code_and_output() {
        let mut c = Command::new("sh");
        c.args(["-c", "echo hello; echo oops >&2; exit 3"]);
        let o = run(c, Duration::from_secs(5), std::future::pending(), None)
            .await
            .unwrap();
        assert_eq!((o.exit_code, o.timed_out), (Some(3), false));
        assert_eq!(o.stdout, b"hello\n");
        assert_eq!(o.stderr, b"oops\n");
    }

    #[tokio::test]
    async fn bounded_capture_detects_excess_without_retaining_it_all() {
        let mut command = Command::new("sh");
        command.args(["-c", "printf 1234567890"]);
        let out = run_with_limit(
            command,
            Duration::from_secs(5),
            std::future::pending(),
            None,
            4,
        )
        .await
        .unwrap();
        assert_eq!(out.stdout, b"12345");
        assert_eq!(out.exit_code, Some(0));
    }

    #[tokio::test]
    async fn a_function_output_over_four_mib_is_detected() {
        let mut command = Command::new("head");
        command.args(["-c", "4194305", "/dev/zero"]);
        let out = run_with_limit(
            command,
            Duration::from_secs(5),
            std::future::pending(),
            None,
            4 << 20,
        )
        .await
        .unwrap();
        assert_eq!(out.stdout.len(), (4 << 20) + 1);
    }

    #[tokio::test]
    async fn a_program_that_will_not_stop_is_killed_on_time() {
        let mut c = Command::new("sh");
        // Ignores the polite signal, and would run for a minute.
        c.args(["-c", "trap '' TERM INT HUP; sleep 60"]);
        let started = std::time::Instant::now();
        let o = run(c, Duration::from_millis(300), std::future::pending(), None)
            .await
            .unwrap();
        assert!(o.timed_out && o.exit_code.is_none());
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "it did not wait for the program"
        );
    }

    #[tokio::test]
    async fn the_cleanup_command_runs_after_a_kill() {
        let marker =
            std::env::temp_dir().join(format!("loamz-runner-cleanup-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let mut main = Command::new("sleep");
        main.arg("60");
        let mut clean = Command::new("touch");
        clean.arg(&marker);
        run(
            main,
            Duration::from_millis(200),
            std::future::pending(),
            Some(clean),
        )
        .await
        .unwrap();
        assert!(marker.exists());
        let _ = std::fs::remove_file(&marker);
    }

    #[tokio::test]
    async fn a_program_that_prints_forever_is_cut_off_at_the_limit() {
        let mut c = Command::new("yes");
        c.arg("spam");
        let o = run(c, Duration::from_millis(500), std::future::pending(), None)
            .await
            .unwrap();
        assert!(
            o.stdout.len() as u64 <= OUTPUT_LIMIT,
            "kept {} bytes",
            o.stdout.len()
        );
    }

    #[test]
    fn the_gvisor_command_has_no_network_and_a_named_container() {
        let g = Gvisor {
            runsc: "/usr/bin/runsc".into(),
            state: "/st".into(),
            rootless: false,
            platform: "systrap".into(),
        };
        let (run, clean) = g.commands("/b".as_ref(), "job-1");
        let args: Vec<_> = run
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "--network=none",
                "--platform=systrap",
                "--root",
                "/st",
                "run",
                "--bundle",
                "/b",
                "job-1"
            ]
        );
        let cleanup: Vec<_> = clean
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            &cleanup[cleanup.len() - 3..],
            ["delete", "--force", "job-1"]
        );
    }
}
