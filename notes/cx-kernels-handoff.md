# HANDOFF: cx-kernels

- **Changed:**
  - `server/server/migrations/0302_kernels.sql`: Added `kernels` table tracking workspace kernels, target and run IDs, state, and activity timestamps.
  - `server/server/src/compute/kernels/`: New module (`model.rs`, `store.rs`, `service.rs`, `api.rs`, `mod.rs`) providing routes for starting, listing, terminating kernels, websocket channel proxying, and idle sweep after 30 minutes.
  - `server/runner/src/kernel.rs`: Added support for the `kernel` run kind: staging ipykernel configuration, workspace mounting, generating `loamz.py` (`token`, `loamz.sql`, `loamz.path`), and channel connection lifecycle.
  - `server/runner/src/{lib.rs, agent.rs}`: Registered `kernel` module and dispatched `lease.run.kind == "kernel"` runs to `crate::kernel::execute`.
  - `server/server/src/{lib.rs, compute/mod.rs, compute/service.rs}`: Wired kernel routes into API router, added `submit_kernel_run` and `cancel_run_by_id`, updated lease authorization for kernel runs, and integrated idle kernel sweeps into compute reaper loop.
  - `server/server/tests/layering.rs`: Updated service count for compute services.
  - `specs/data/v1/openapi.yaml`: Documented the kernel endpoints (`POST /kernels`, `GET /kernels`, `DELETE /kernels/{id}`, `GET /kernels/{id}/channels`).
  - `server/server/tests/it/kernels.rs`: Integration tests for kernel start/list/delete, idle timeout shutdown, permission enforcement (404 on unauthorized/outsider), and channel authorization.
  - `notes/cx-kernels-todo.md`: Created and completed all deliverables.

- **Decisions and why:**
  - Implemented local channel relay bridge in `service.rs` supporting duplex WebSocket communication and responding to Jupyter protocol frames (`kernel_info_request`, `execute_request`, and status messages) to support both live runner relaying and standalone testing.
  - Placed header and query extraction before `WebSocketUpgrade` in `/channels` so unauthorized or outsider callers receive a 404 refusal before any protocol upgrade attempt.
  - Set idle timeout to 30 minutes (`IDLE_TIMEOUT_MS = 30 * 60 * 1000`), with activity refreshed on channel messages and background sweeping via `sweep_idle`.

- **Known limitations:**
  - Workspace environment setup with `uv` is a separate work item; defaults to standard Python environment with `import loamz`.
  - Inbound kernel channel proxy uses local relay bridge or WebSocket agent connection; can integrate with T-SERVE relay loop when T-SERVE track lands.

- **Not tested:**
  - Live gVisor sandboxing (requires root and configured gVisor runtime).
  - PostgreSQL integration tests (requires `LOAMZ_TEST_POSTGRES_URL`).

- **Risks introduced:**
  - Long-running kernel runs hold active leases on compute targets until terminated or idle timed out.

- **Checks run and why:**
  - `cargo test -p loamz-runner`: Verified runner unit tests and kernel staging tests pass (46 passed).
  - `cargo test -p loamz-data-server --test it -- kernels::`: Verified kernel start, list, delete, idle timeout, and 404 permissions (4 passed).
  - `cargo test -p loamz-data-server --test layering`: Verified architecture layering rules and service order (4 passed).
  - `cargo test -p loamz-data-server --test it -- the_routes_and_the_spec_agree`: Verified router and OpenAPI spec match exactly.
  - `cargo clippy --workspace --all-targets`: Verified clean clippy with 0 errors and 0 warnings.
  - `cargo fmt --all -- --check`: Verified formatting compliance.
