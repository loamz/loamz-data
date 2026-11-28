# HANDOFF: lead-serving-runner

- **Changed:**
  - `server/runner/src/serve/`: `mod.rs` (a serve run: files, sandbox, ready, relay, cancel, failed with log tail), `files.rs` (the model's files),
    `link.rs` (the private socket and frames to the forwarder), `relay.rs` (long poll `next`, answer `respond`, up to 8 in flight).
  - `server/runner/src/sandbox/loamz_serve.py`: runs in the sandbox, starts `mlflow models serve --env-manager local` on loopback, forwards calls.
  - `agent.rs`: a serve lease runs in its own task (the machine keeps taking other work); one heartbeat loop for all runs, which beats at once with
    `?ready=true` when the model answers. `work.rs`/`main.rs`: `Machine.serving_rootfs` from `LOAMZ_SERVING_ROOTFS` (optional).
  - `rootfs/Dockerfile.serving` and `build.sh --serving`; `docs/ops/serving-image.md`.
  - Server: `lease_serve` now reads the secrets the endpoint's `env` names from the vault (they were not in the lease), fails the run plainly if it cannot.
    Test added to `serve_run_lifecycle`.
  - Tests: `tests/serving_files.rs` (real HTTP harness, path and size checks), `tests/serving.rs` (ignored; gVisor), unit tests in `serve/*`.
- **Decisions and why:**
  - Direction of the socket: the brief said the forwarder "accepts on a Unix socket mounted from the host". I made the forwarder connect out to a socket
    the runner listens on, 8 connections. Same single-request-per-connection protocol, but gVisor needs only `--host-uds=open` (what the SQL doors
    already use); sandbox-side listening needs `create`, which lets the sandbox make sockets on the host. The runner decides every request (ping or call);
    the forwarder takes no address, path or header from it.
  - Python 3.14 in the serving image (the MLflow venv that saves models is 3.14); skops is in it because MLflow 3.18 saves scikit-learn models with skops.
  - A scorer that cannot be passed on (non-JSON, status the server refuses) becomes 502; a non-JSON error keeps its 4xx/5xx; timeout (55 s) is 504.
  - Model limits: 500 files, 1 GiB a file, 2 GiB total; log tails 24 KiB each (the server keeps 64 KiB).
- **Known limitations:**
  - The agent does not cap how many serve runs it holds at once; the server's per-target memory limit and the run caps are the only bound.
  - Only the scikit-learn flavor (plus pandas, numpy, scipy, pyarrow) is in the image. Other flavors need their libraries added.
  - The model's own prints go to the log tail (the server's `logs` route); MLflow/uvicorn do not print request bodies, but a model that prints them would.
  - Readiness waits at most five minutes, then the run fails.
  - Without root, gVisor does not enforce memory and process limits (as for all runs); this machine is rootless.
- **Not tested:**
  - The whole path through a real server (register a model with `mlflow.sklearn.log_model`, create an endpoint, call `/invocations`, stop, scale to zero):
    the model-files routes (`GET /api/v1/agent/serve/{run}/files[/{path}]`) are not on main yet. The runner codes to the contract in the brief and its tests use a
    harness server that follows it. To do when the routes are merged: own server on a free port with a fresh database (`scripts/e2e-run.sh` shows how), a
    machine with `LOAMZ_SERVING_ROOTFS` set, then the steps above.
  - Postgres variant of the server test (needs `LOAMZ_TEST_POSTGRES_URL`); the SQLite one passes.
  - Memory/pid limits inside gVisor (rootless here), systrap platform (WSL2 needs ptrace), ARM.
  - A model that returns more than 4 MiB, 8 calls at once, and a scorer that hangs for 55 s are covered by code paths and framing tests, not by a gVisor run.
- **Risks introduced:**
  - Untrusted model code runs in the sandbox with the lease's memory/CPU and the endpoint's secrets in its environment (that is the point of `env`);
    it can connect to the relay socket, but that socket only carries calls meant for this model.
  - Stale sandboxes: a container with the run's name is deleted before start; an agent that dies hard leaves the run to lease expiry on the server.
- **Checks run and why:** see the final report of the task (focused tests, clippy, the gVisor test on this machine).
