# The serving runner (branch task/lead-serving-runner)

Read `tasks/README.md`, `AGENTS.md` (no stand-ins), `docs/proposals/0017-serving-and-features.md` (Serving), `notes/cx-serving-handoff.md` (the server
half, on main) and `docs/product/stability-plan.md` (lane C). Runner crate (`server/runner/`) and its sandbox files; the server is not yours except
where a step says. Follow the 2-minute test rule in `CLAUDE.md`.

## Why
The server half of serving is on main: an endpoint starts a run of kind `serve` that a machine leases; the machine must start the model server in
its sandbox, tell the server it is ready (`ready=true` on the existing run heartbeat), and relay requests: `POST /api/v1/agent/serve/{run}/next`
(long poll) returns `{id, body, content_type}`; the runner answers `POST /api/v1/agent/serve/{run}/respond/{id}` with `{status, body, content_type}`.
Nothing on the machine does that yet.

## Do
1. **Lease and lifecycle** (`agent.rs`, `work.rs`): kind `serve`, `timeout_s: 0`, no general-purpose token. The run lives until the server cancels it
   (the heartbeat answer says so) or the model server dies (then report failed with the log tail). Memory and CPU limits from the lease, written into
   the sandbox's own OCI config like other runs. Secrets named in the definition's `env` arrive the way other runs get theirs.
2. **The model's files** (the contract the lead's other branch implements; code to it, and when it is on main, use it):
   `GET /api/v1/agent/serve/{run}/files` → `{"version", "logged_model", "files":[{"path","size"}]}` and `GET /api/v1/agent/serve/{run}/files/{path}` → bytes,
   with the agent's own secret. Download into a per-run folder, verify sizes, refuse any path that is not a plain relative one (no `..`, no absolute, no
   links), mount it read-only into the sandbox. Clean up when the run ends.
3. **The sandbox image:** `server/runner/rootfs/build.sh` makes Python and DuckDB. Add what `mlflow models serve` needs to score a scikit-learn model
   (the model's own `requirements.txt` is not installed at run time: the sandbox has no network; the image carries MLflow's scoring dependencies and
   scikit-learn, numpy, pandas, scipy, and says so in `docs/ops/`). Keep the SQL image small: build a second rootfs for serving, selected by run kind.
4. **The model server:** run `mlflow models serve -m <folder> --env-manager local` (the standard tool) inside the sandbox on loopback. The sandbox has
   no network, so the runner cannot reach that loopback: put a tiny forwarder inside the sandbox (a Python file in `src/sandbox/`) that accepts on a
   Unix socket mounted from the host and proxies to the loopback scorer, one request at a time per connection, with a time limit. Ready means the
   scorer answers `GET /ping` through the socket; only then send `ready=true`.
5. **The relay loop:** long-poll `/next` (20 s), forward each request through the socket, return `{status, body, content_type}` (body JSON only, at most
   4 MiB each way, as the server caps), never forward or log request or response bodies, errors from the scorer become its status, a scorer that
   does not answer in the call's time becomes 504 from the server's side (do not retry a claimed call). Up to 8 calls in flight.
6. **Proof:** unit tests for path checks and the relay's framing; an `--ignored` gVisor test like `tests/gvisor.rs`: save a real scikit-learn model
   with `mlflow.sklearn.save_model` into a folder, serve it in gVisor, relay a call, compare the prediction with `load_model(...).predict(...)`, check
   a second call after the first, then cancel and see the sandbox gone. When the lead's model-files branch is on main (the lead will message you),
   run the whole path through a real server: register a model with `mlflow.sklearn.log_model`, create an endpoint, call `/invocations`, see 200 and
   the number; stop it and see it stop; wait past idle and see it scale to zero. Use your own server (fresh database, free port; see
   `scripts/e2e-run.sh`), never the dev stack on 8020 or the site on 5180.

## Done means
`cargo test -p loamz-runner` (non-ignored) and clippy pass; the gVisor test passes on this machine (`scripts/fetch-runsc.sh`, the serving rootfs
built, `LOAMZ_RUNSC` and `LOAMZ_ROOTFS` set); the end-to-end through a real server is run, or its absence is said plainly. Handoff in
`notes/lead-serving-runner-handoff.md` with what you ran and could not. Commit on your branch; do not merge, do not push.
