//! What a sandbox is allowed, and the OCI runtime config that enforces it. Pure: no files, no processes.

use std::path::PathBuf;

use serde_json::{Value, json};

/// Everything a run may have. Nothing else exists inside: no network, no host files, no credentials.
#[derive(Clone, Debug)]
pub struct Sandbox {
    /// A root filesystem with the interpreter and libraries (read-only inside).
    pub rootfs: PathBuf,
    /// Folders the code may read, mounted read-only at `/inputs/<name>`.
    pub inputs: Vec<(String, PathBuf)>,
    /// Folders the code imports from, as paths inside the sandbox (under `/inputs/<name>`): put on `PYTHONPATH` in this order.
    pub python_path: Vec<String>,
    /// Secrets the job asked for, as environment variable name and value. Only `LOAMZ_SECRET_*` names are accepted (see `secret_env`).
    pub secrets: Vec<(String, String)>,
    /// The one folder the code may write, mounted at `/workspace`.
    pub workspace: PathBuf,
    /// Use a bounded temporary filesystem for a function call.
    pub function_workspace: bool,
    pub args: Vec<String>,
    pub memory_bytes: u64,
    pub pids_max: u64,
    /// Share of one CPU in thousandths (1000 = one full CPU).
    pub cpu_millis: u64,
    pub user: User,
}

/// Whether a name is one a job's secret may have: `LOAMZ_SECRET_` and then capitals, digits and underscores.
#[must_use]
pub fn secret_env(name: &str) -> bool {
    name.strip_prefix("LOAMZ_SECRET_").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    })
}

/// Replaces every secret value in a piece of output with `***`, so a job that prints one does not leave it in its logs.
#[must_use]
pub fn scrub(text: &str, secrets: &[(String, String)]) -> String {
    let mut out = text.to_owned();
    for (_, value) in secrets {
        if !value.is_empty() {
            out = out.replace(value.as_str(), "***");
        }
    }
    out
}

/// The user the code runs as inside the sandbox. Nobody: no files of its own, no privileges.
pub const SANDBOX_UID: u32 = 65534;

/// Who the code is inside the sandbox, which depends on what the machine can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum User {
    /// `nobody`, an id of its own: needs a machine where the agent is root, so files can be handed to that id.
    Nobody,
    /// Without root, gVisor can map only the agent's own user into the sandbox, and it appears there as root of an empty user
    /// namespace. It has no capabilities and cannot gain any (they are dropped, and `noNewPrivileges` is set), and the sandbox
    /// has no way to name any other user on the machine.
    MappedRoot,
}

impl User {
    #[must_use]
    pub fn uid(self) -> u32 {
        match self {
            Self::Nobody => SANDBOX_UID,
            Self::MappedRoot => 0,
        }
    }
}

pub const MAX_MEMORY_BYTES: u64 = 8 << 30;
pub const MAX_PIDS: u64 = 1024;

impl Sandbox {
    /// # Errors
    /// What is wrong, if the request asks for something unsafe or meaningless.
    pub fn validate(&self) -> Result<(), String> {
        if self.args.is_empty() {
            return Err("there is nothing to run".into());
        }
        if self.memory_bytes == 0 || self.memory_bytes > MAX_MEMORY_BYTES {
            return Err("memory must be set, and at most 8 GiB".into());
        }
        if self.pids_max == 0 || self.pids_max > MAX_PIDS {
            return Err("the process limit must be set, and at most 1024".into());
        }
        if self.cpu_millis == 0 || self.cpu_millis > 8000 {
            return Err("cpu must be set, and at most 8 CPUs".into());
        }
        for (name, path) in &self.inputs {
            let plain = !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
            if !plain || !path.is_absolute() {
                return Err(format!(
                    "input {name:?} must have a plain name and an absolute path"
                ));
            }
        }
        for dir in &self.python_path {
            let inside = dir == "/inputs"
                || dir.strip_prefix("/inputs/").is_some_and(|rest| {
                    rest.split('/')
                        .all(|p| !p.is_empty() && p != "." && p != "..")
                });
            if !inside || dir.contains(':') {
                return Err(format!(
                    "python path {dir:?} must be a folder under /inputs"
                ));
            }
        }
        if !self.rootfs.is_absolute() || !self.workspace.is_absolute() {
            return Err("rootfs and workspace must be absolute paths".into());
        }
        Ok(())
    }
}

fn bind(source: &std::path::Path, destination: &str, mode: &str) -> Value {
    // `nosuid`/`nodev` on every mount; `noexec` keeps the workspace from running binaries the code wrote itself.
    let mut options = vec!["rbind", mode, "nosuid", "nodev"];
    if destination == "/workspace" {
        options.push("noexec");
    }
    json!({"destination": destination, "type": "bind", "source": source.display().to_string(), "options": options})
}

/// The OCI config for one run.
///
/// # Errors
/// If the sandbox itself is not valid.
pub fn oci_config(s: &Sandbox) -> Result<Value, String> {
    s.validate()?;
    let mut mounts = vec![
        json!({"destination": "/proc", "type": "proc", "source": "proc"}),
        json!({"destination": "/tmp", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "nodev", "noexec", "size=64m"]}),
        if s.function_workspace {
            json!({"destination": "/workspace", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "nodev", "noexec", "size=1006632960", format!("uid={}", s.user.uid()), format!("gid={}", s.user.uid()), "mode=0700".to_owned()]})
        } else {
            bind(&s.workspace, "/workspace", "rw")
        },
    ];
    for (name, path) in &s.inputs {
        mounts.push(bind(path, &format!("/inputs/{name}"), "ro"));
    }
    let mut env = vec![
        "PATH=/usr/local/bin:/usr/bin:/bin".to_owned(),
        "HOME=/workspace".to_owned(),
        "LANG=C.UTF-8".to_owned(),
    ];
    if !s.python_path.is_empty() {
        // The inputs are read-only, so Python could not keep compiled files there anyway.
        env.push(format!("PYTHONPATH={}", s.python_path.join(":")));
        env.push("PYTHONDONTWRITEBYTECODE=1".to_owned());
    }
    for (name, value) in &s.secrets {
        if !secret_env(name) || value.contains('\0') {
            return Err(format!("{name} is not a secret the sandbox may be given"));
        }
        env.push(format!("{name}={value}"));
    }
    Ok(json!({
        "ociVersion": "1.0.2",
        "process": {
            "terminal": false,
            "user": {"uid": s.user.uid(), "gid": s.user.uid()},
            "args": s.args,
            "env": env,
            "cwd": "/workspace",
            "noNewPrivileges": true,
            "capabilities": {"bounding": [], "effective": [], "inheritable": [], "permitted": [], "ambient": []},
            "rlimits": [{"type": "RLIMIT_NOFILE", "hard": 1024, "soft": 1024}, {"type": "RLIMIT_CORE", "hard": 0, "soft": 0}],
        },
        "root": {"path": s.rootfs.display().to_string(), "readonly": true},
        "hostname": "sandbox",
        "mounts": mounts,
        "linux": {
            // A new, empty network namespace (no `path`): the code has no network at all.
            "namespaces": [{"type": "pid"}, {"type": "network"}, {"type": "ipc"}, {"type": "uts"}, {"type": "mount"}],
            "resources": {
                "memory": {"limit": s.memory_bytes, "swap": s.memory_bytes},
                "pids": {"limit": s.pids_max},
                "cpu": {"quota": s.cpu_millis * 100, "period": 100_000},
            },
            "maskedPaths": ["/proc/kcore", "/proc/keys", "/proc/sched_debug", "/proc/timer_list"],
            "readonlyPaths": ["/proc/bus", "/proc/fs", "/proc/irq", "/proc/sys", "/proc/sysrq-trigger"],
        },
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    pub fn sandbox() -> Sandbox {
        Sandbox {
            rootfs: "/srv/rootfs".into(),
            inputs: vec![("sales".into(), "/data/sales".into())],
            function_workspace: false,
            python_path: vec![],
            secrets: vec![],
            workspace: "/work/run1".into(),
            args: vec!["python3".into(), "analysis.py".into()],
            memory_bytes: 512 << 20,
            pids_max: 64,
            cpu_millis: 1000,
            user: User::Nobody,
        }
    }

    #[test]
    fn function_workspace_is_bounded_and_passes_the_gate() {
        let mut function = sandbox();
        function.function_workspace = true;
        let config = oci_config(&function).unwrap();
        let mount = config["mounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["destination"] == "/workspace")
            .unwrap();
        assert_eq!(mount["type"], "tmpfs");
        assert!(
            mount["options"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x == "size=1006632960")
        );
        crate::check::verify(&config, function.user).unwrap();
    }

    #[test]
    fn the_config_has_every_limit_and_no_network() {
        let c = oci_config(&sandbox()).unwrap();
        assert_eq!(c["linux"]["resources"]["memory"]["limit"], 512u64 << 20);
        assert_eq!(c["linux"]["resources"]["pids"]["limit"], 64);
        assert_eq!(c["root"]["readonly"], true);
        assert_eq!(c["process"]["noNewPrivileges"], true);
        let net = c["linux"]["namespaces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["type"] == "network")
            .unwrap();
        assert!(net.get("path").is_none(), "an empty network of its own");
    }

    #[test]
    fn inputs_are_read_only_and_the_workspace_is_the_one_writable_place() {
        let c = oci_config(&sandbox()).unwrap();
        let mounts = c["mounts"].as_array().unwrap();
        let opts = |dest: &str| -> Vec<String> {
            mounts.iter().find(|m| m["destination"] == dest).unwrap()["options"]
                .as_array()
                .unwrap()
                .iter()
                .map(|o| o.as_str().unwrap().to_owned())
                .collect()
        };
        assert!(opts("/inputs/sales").contains(&"ro".to_owned()));
        assert!(opts("/workspace").contains(&"rw".to_owned()));
        assert!(opts("/workspace").contains(&"noexec".to_owned()));
    }

    #[test]
    fn secrets_are_given_as_environment_and_scrubbed_from_output() {
        let mut s = sandbox();
        s.secrets = vec![("LOAMZ_SECRET_PG_PASSWORD".into(), "hunter2".into())];
        let config = oci_config(&s).unwrap();
        let env: Vec<&str> = config["process"]["env"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(env.contains(&"LOAMZ_SECRET_PG_PASSWORD=hunter2"));
        assert_eq!(
            scrub("login hunter2 ok hunter2", &s.secrets),
            "login *** ok ***"
        );
        for bad in ["PATH", "LOAMZ_SECRET_", "LOAMZ_SECRET_a", "LD_PRELOAD"] {
            s.secrets = vec![(bad.into(), "x".into())];
            assert!(oci_config(&s).is_err(), "{bad}");
        }
    }

    #[test]
    fn python_path_is_set_in_order_and_only_for_folders_under_inputs() {
        let env = |s: &Sandbox| -> Vec<String> {
            oci_config(s).unwrap()["process"]["env"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e.as_str().unwrap().to_owned())
                .collect()
        };
        assert!(!env(&sandbox()).iter().any(|e| e.starts_with("PYTHONPATH")));
        let mut s = sandbox();
        s.python_path = vec!["/inputs/code/common".into(), "/inputs/sales".into()];
        let set = env(&s);
        assert!(set.contains(&"PYTHONPATH=/inputs/code/common:/inputs/sales".to_owned()));
        assert!(set.contains(&"PYTHONDONTWRITEBYTECODE=1".to_owned()));
        for bad in [
            "/etc",
            "inputs/x",
            "/inputs/../etc",
            "/inputs//x",
            "/inputs/a:/etc",
            "/inputs/x/./y",
        ] {
            let mut s = sandbox();
            s.python_path = vec![bad.into()];
            assert!(oci_config(&s).is_err(), "{bad}");
        }
    }

    #[test]
    fn unsafe_or_meaningless_requests_are_refused() {
        let mut s = sandbox();
        s.memory_bytes = 0;
        assert!(oci_config(&s).is_err());
        let mut s = sandbox();
        s.pids_max = 100_000;
        assert!(oci_config(&s).is_err());
        let mut s = sandbox();
        s.args.clear();
        assert!(oci_config(&s).is_err());
        let mut s = sandbox();
        s.inputs.push(("../x".into(), "/data".into()));
        assert!(oci_config(&s).is_err());
        let mut s = sandbox();
        s.workspace = "relative".into();
        assert!(oci_config(&s).is_err());
    }
}
