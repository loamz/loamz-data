//! Runs real code in a real gVisor sandbox. Skipped unless both are given:
//!   `LOAMZ_RUNSC=/path/to/runsc` and `LOAMZ_ROOTFS=/path/to/an/unpacked/python/image`.
//! Set `LOAMZ_PLATFORM=ptrace` where systrap cannot start (WSL2). Set `LOAMZ_ROOTLESS=1` when not root (then memory and process limits cannot be enforced and those tests are skipped).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::{path::PathBuf, time::Duration};

use loamz_runner::{
    check::verify,
    exec::{Gvisor, Outcome, prepare_workspace, run},
    spec::{Sandbox, User, oci_config},
};

struct Lab {
    gv: Gvisor,
    rootfs: PathBuf,
    dir: PathBuf,
    rootless: bool,
}

fn lab() -> Lab {
    let runsc =
        PathBuf::from(std::env::var("LOAMZ_RUNSC").expect("set LOAMZ_RUNSC to run gVisor tests"));
    let rootfs =
        PathBuf::from(std::env::var("LOAMZ_ROOTFS").expect("set LOAMZ_ROOTFS to run gVisor tests"));
    let rootless = std::env::var("LOAMZ_ROOTLESS").is_ok();
    let dir = std::env::temp_dir().join(format!("loamz-runner-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    Lab {
        gv: Gvisor {
            runsc,
            state: dir.join("state"),
            rootless,
            platform: std::env::var("LOAMZ_PLATFORM").unwrap_or_else(|_| "systrap".into()),
        },
        rootfs,
        dir,
        rootless,
    }
}

impl Lab {
    /// Runs python code with the given limits; returns the outcome and the workspace folder.
    async fn python(
        &self,
        name: &str,
        code: &str,
        memory: u64,
        pids: u64,
        seconds: u64,
    ) -> (Outcome, PathBuf) {
        let ws = self.dir.join(format!("{name}-ws"));
        let user = if self.rootless {
            User::MappedRoot
        } else {
            User::Nobody
        };
        prepare_workspace(&ws, user).unwrap();
        let sandbox = Sandbox {
            rootfs: self.rootfs.clone(),
            inputs: vec![],
            workspace: ws.clone(),
            function_workspace: false,
            python_path: vec![],
            secrets: vec![],
            args: vec!["python3".into(), "-c".into(), code.into()],
            memory_bytes: memory,
            pids_max: pids,
            cpu_millis: 1000,
            user,
        };
        let config = oci_config(&sandbox).unwrap();
        verify(&config, user).expect("the config passes the check before anything runs");
        let bundle = self.dir.join(format!("{name}-bundle"));
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join("config.json"), config.to_string()).unwrap();
        if std::env::var("LOAMZ_KEEP").is_ok() {
            std::fs::write(
                std::env::temp_dir().join(format!("{name}-config.json")),
                config.to_string(),
            )
            .unwrap();
        }
        let (cmd, clean) = self.gv.commands(&bundle, name);
        (
            run(
                cmd,
                Duration::from_secs(seconds),
                std::future::pending(),
                Some(clean),
            )
            .await
            .unwrap(),
            ws,
        )
    }
}

fn show(o: &Outcome) -> String {
    format!(
        "exit={:?} timed_out={} stdout={:?} stderr={:?}",
        o.exit_code,
        o.timed_out,
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test]
#[ignore = "requires a configured gVisor runtime and root filesystem"]
async fn code_runs_and_writes_only_to_its_workspace() {
    let lab = lab();
    let code = "open('/workspace/out.txt','w').write('chart'); print(6*7)\ntry:\n open('/etc/evil','w')\nexcept OSError as e: print('root is read-only')";
    let (o, ws) = lab.python("write", code, 512 << 20, 64, 60).await;
    let text =
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.exit_code, Some(0), "{text}");
    assert!(
        text.contains("42") && text.contains("root is read-only"),
        "{text}"
    );
    assert_eq!(
        std::fs::read_to_string(ws.join("out.txt")).unwrap(),
        "chart",
        "the workspace is how output leaves"
    );
}

#[tokio::test]
#[ignore = "requires a configured gVisor runtime and root filesystem"]
async fn code_has_no_network() {
    let lab = lab();
    let code = "import socket\ns=socket.socket(); s.settimeout(3)\ntry:\n s.connect(('1.1.1.1',53)); print('REACHED')\nexcept OSError as e: print('no network')";
    let (o, _) = lab.python("net", code, 512 << 20, 64, 60).await;
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(
        text.contains("no network") && !text.contains("REACHED"),
        "{text}"
    );
}

#[tokio::test]
#[ignore = "requires a configured gVisor runtime and root filesystem"]
async fn a_program_that_will_not_stop_is_killed_and_its_container_removed() {
    let lab = lab();
    let started = std::time::Instant::now();
    let (o, _) = lab
        .python("loop", "while True: pass", 512 << 20, 64, 4)
        .await;
    assert!(o.timed_out);
    assert!(started.elapsed() < Duration::from_secs(20));
    let left = std::process::Command::new(&lab.gv.runsc)
        .arg("--root")
        .arg(&lab.gv.state)
        .arg("list")
        .output()
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&left.stdout).contains("loop"),
        "no container left behind"
    );
}

#[tokio::test]
#[ignore = "requires gVisor with enforced cgroup limits"]
async fn the_memory_limit_stops_a_program_that_asks_for_too_much() {
    let lab = lab();
    assert!(
        !lab.rootless,
        "memory limits need root (runsc makes its own cgroup)"
    );
    // The control: a modest allocation under the same limit works, so a failure below is the limit and nothing else.
    let (ok, _) = lab
        .python(
            "mem-ok",
            "x = bytearray(64*1024*1024); print('GOT IT')",
            256 << 20,
            64,
            60,
        )
        .await;
    assert!(
        String::from_utf8_lossy(&ok.stdout).contains("GOT IT"),
        "{}",
        show(&ok)
    );
    let (o, _) = lab
        .python(
            "mem",
            "x = bytearray(900*1024*1024); print('GOT IT')",
            256 << 20,
            64,
            60,
        )
        .await;
    println!("memory test: {}", show(&o));
    assert!(
        !String::from_utf8_lossy(&o.stdout).contains("GOT IT") && o.exit_code != Some(0),
        "{}",
        show(&o)
    );
}

/// How the limit shows depends on the platform: under `ptrace` the sandbox is killed whole at the limit (exit 2); under
/// `systrap` it stalls, and the run's clock ends it. Both contain the bomb, so this asserts only that: it never finishes,
/// and nothing is left behind.
///
/// gVisor makes one host thread for each thread of the code, so `pids.limit` is a limit on those. When it is reached the
/// sandbox is killed whole (it cannot make another thread); `fork()` is not given a polite error. That still contains a
/// fork bomb, fail-closed, and this test proves it: a small number of forks works under the limit (the control), the bomb
/// does not get to the end, and nothing of it is left on the host afterwards.
#[tokio::test]
#[ignore = "requires gVisor with enforced cgroup limits"]
async fn the_process_limit_stops_a_fork_bomb() {
    let lab = lab();
    assert!(!lab.rootless, "process limits need root");
    let program = |max: u32| {
        format!(
            "import os,time\nn=0\ntry:\n while n<{max}:\n  if os.fork()==0:\n   time.sleep(2); os._exit(0)\n  n+=1\nexcept OSError as e: print('refused')\nprint('forks', n)"
        )
    };
    let limit = 256;
    let (control, _) = lab
        .python("pids-control", &program(20), 512 << 20, limit, 60)
        .await;
    println!("control: {}", show(&control));
    assert!(
        String::from_utf8_lossy(&control.stdout).contains("forks 20"),
        "{}",
        show(&control)
    );

    let (bomb, _) = lab
        .python("pids-bomb", &program(2000), 512 << 20, limit, 20)
        .await;
    println!("bomb: {}", show(&bomb));
    assert!(
        !String::from_utf8_lossy(&bomb.stdout).contains("forks 2000"),
        "the bomb ran to the end: {}",
        show(&bomb)
    );
    let list = std::process::Command::new(&lab.gv.runsc)
        .arg("--root")
        .arg(&lab.gv.state)
        .arg("list")
        .output()
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&list.stdout).contains("pids-bomb"),
        "no container left behind"
    );
}

/// The second layer behind the server's parser: even a statement that got past it cannot reach a file, write one, or unlock `DuckDB`.
#[tokio::test]
#[ignore = "requires a configured gVisor runtime and root filesystem"]
async fn duckdb_is_locked_down_even_if_a_statement_got_past_the_parser() {
    let lab = lab();
    let attacks = [
        "SELECT * FROM read_text('/etc/hosts')",
        "SELECT * FROM read_csv('/etc/passwd')",
        "SELECT * FROM glob('/*')",
        "COPY (SELECT 1) TO '/workspace/stolen.csv'",
        "ATTACH '/workspace/other.db' AS other",
        "INSTALL httpfs",
        "LOAD httpfs",
        "SET enable_external_access = true",
        "SET allowed_directories = ['/']",
        "SET lock_configuration = false",
        "PRAGMA enable_external_access",
    ];
    for (i, sql) in attacks.iter().enumerate() {
        // The runner's own script, pointed at a spec the test writes into the workspace.
        let spec = serde_json::json!({"sql": sql, "limit": 10, "tables": [], "memory_mb": 256})
            .to_string();
        let script =
            loamz_runner::work::RUN_SQL.replace("/inputs/job/spec.json", "/workspace/spec.json");
        let helper = loamz_runner::work::LOAMZ_SQL;
        let code = format!(
            "import sys\nsys.path.insert(0, '/workspace')\nopen('/workspace/loamz_sql.py','w').write({helper:?})\nopen('/workspace/spec.json','w').write({spec:?})\nexec(compile({script:?}, 'run_sql', 'exec'))"
        );
        let (o, ws) = lab
            .python(&format!("lock-{i}"), &code, 512 << 20, 64, 60)
            .await;
        let text = std::fs::read_to_string(ws.join("result.json")).unwrap_or_default();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        assert!(
            v["error"].is_string(),
            "{sql} was not refused: {} {text}",
            show(&o)
        );
        assert!(
            !ws.join("stolen.csv").exists() && !ws.join("other.db").exists(),
            "{sql} wrote a file"
        );
    }
    // And a plain statement still works under the same lock.
    let spec = serde_json::json!({"sql": "SELECT 6 * 7 AS answer", "limit": 10, "tables": [], "memory_mb": 256}).to_string();
    let script =
        loamz_runner::work::RUN_SQL.replace("/inputs/job/spec.json", "/workspace/spec.json");
    let helper = loamz_runner::work::LOAMZ_SQL;
    let code = format!(
        "import sys\nsys.path.insert(0, '/workspace')\nopen('/workspace/loamz_sql.py','w').write({helper:?})\nopen('/workspace/spec.json','w').write({spec:?})\nexec(compile({script:?}, 'run_sql', 'exec'))"
    );
    let (_, ws) = lab.python("lock-ok", &code, 512 << 20, 64, 60).await;
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(ws.join("result.json")).unwrap()).unwrap();
    assert_eq!(v["rows"][0][0], 42, "{v}");
}

/// Even with an egress door, a sandboxed job reaches ONLY its declared Postgres via the Unix socket
/// (with no password inside the sandbox) and cannot reach any other host or port.
#[tokio::test]
#[ignore = "requires a configured gVisor runtime, root filesystem, and dev Postgres on 127.0.0.1:55434"]
async fn egress_door_reaches_declared_postgres_and_nothing_else() {
    let _ = tracing_subscriber::fmt().with_env_filter("warn").try_init();
    use loamz_runner::egress::{EgressDoors, EgressGrant};
    let lab = lab();
    let egress_dir = lab.dir.join("egress");
    let grant = EgressGrant {
        name: "devpg".into(),
        host: "127.0.0.1".into(),
        port: 55434,
        kind: "postgres".into(),
        database: "data".into(),
        username: "data".into(),
        password: "data-dev-only".into(),
        allowed_hosts: vec!["127.0.0.1".into()],
    };
    let doors = EgressDoors::start(&egress_dir, &[grant]).unwrap();

    let ws = lab.dir.join("egress-ws");
    let user = if lab.rootless {
        User::MappedRoot
    } else {
        User::Nobody
    };
    prepare_workspace(&ws, user).unwrap();
    let job_dir = lab.dir.join("egress-job");
    std::fs::create_dir_all(&job_dir).unwrap();
    std::fs::write(
        job_dir.join("loamz_doors.py"),
        loamz_runner::work::LOAMZ_DOORS,
    )
    .unwrap();

    let code = r#"
import socket, struct, sys
sys.path.insert(0, '/inputs/job')
import loamz_doors

# 1. Direct network to Postgres or external IP must fail (sandbox has no network).
for addr in [('127.0.0.1', 55434), ('1.1.1.1', 80)]:
    try:
        s = socket.create_connection(addr, timeout=2.0)
        s.close()
        sys.exit(f"unexpected direct connection to {addr}")
    except OSError:
        pass

# 2. Declared egress door succeeds without password inside the sandbox.
host, port = loamz_doors.egress('devpg')
s = socket.create_connection((host, port), timeout=5.0)
params = b'user\x00nobody\x00database\x00data\x00\x00'
s.sendall(struct.pack('!II', 8 + len(params), 196608) + params)
buf = s.recv(4096)
assert buf.startswith(b'R\x00\x00\x00\x08\x00\x00\x00\x00'), f"expected AuthenticationOk, got {buf!r}"
s.sendall(b'Q\x00\x00\x00\x0dSELECT 1\x00')
resp = s.recv(4096)
assert b'1' in resp, f"expected SELECT 1 result, got {resp!r}"
s.sendall(b'X\x00\x00\x00\x04')
s.close()
print("EGRESS_OK")
"#;
    let sandbox = Sandbox {
        rootfs: lab.rootfs.clone(),
        inputs: vec![("job".into(), job_dir), ("egress".into(), egress_dir)],
        workspace: ws,
        function_workspace: false,
        python_path: vec![],
        secrets: vec![],
        args: vec!["python3".into(), "-c".into(), code.into()],
        memory_bytes: 256 << 20,
        pids_max: 32,
        cpu_millis: 1000,
        user,
    };
    let config = oci_config(&sandbox).unwrap();
    verify(&config, user).unwrap();
    let bundle = lab.dir.join("egress-bundle");
    std::fs::create_dir_all(&bundle).unwrap();
    std::fs::write(bundle.join("config.json"), config.to_string()).unwrap();
    let (cmd, clean) = lab.gv.worker_commands(&bundle, "egress-test");
    let o = run(
        cmd,
        Duration::from_secs(30),
        std::future::pending(),
        Some(clean),
    )
    .await
    .unwrap();
    doors.close().await;
    assert_eq!(o.exit_code, Some(0), "{}", show(&o));
    assert!(
        String::from_utf8_lossy(&o.stdout).contains("EGRESS_OK"),
        "{}",
        show(&o)
    );
}
