# HANDOFF: cx-pipelines-api

- **Changed:**
  - `server/server/src/compute/pipelines/overview.rs`: new module implementing overview services and routes for pipelines (summary listing with status and last run, runs with steps and loamz_run_id mapping, trigger, cancel, retry step, pause, resume, and is_paused helper).
  - `server/server/src/compute/pipelines/door.rs`: made `token_for` `pub(crate)` so overview can mint tokens with caller grants.
  - `server/server/src/compute/pipelines/mod.rs`: exported `pub mod overview;`.
  - `server/server/src/compute/pipelines/api.rs`: updated `GET /api/v1/workspaces/{ws}/pipelines/{id}` to return `schedule`, `paused`, and `owner`.
  - `server/server/src/lib.rs`: merged `compute::pipelines::overview::routes()`.
  - `specs/data/v1/openapi.yaml`: appended routes for pipelines overview under `# cx-pipelines-api`.
  - `server/server/tests/it/common/mod.rs`: added `server_with_airflow` test helper.
  - `server/server/tests/it/main.rs`: registered `mod pipelines_overview;`.
  - `server/server/tests/it/pipelines_overview.rs`: comprehensive test suite covering fake Airflow endpoints, listing, runs, steps with `loamz_run_id`, permissions (SELECT vs EXECUTE vs 404), trigger (202 / 409 conflict when paused), cancel, retry, pause/resume, agent token pairs, audit log entries, and real Airflow roundtrip test.

- **WIRE:**
  - `server/server/src/lib.rs`: `.merge(compute::pipelines::overview::routes())`
  - `server/server/src/compute/pipelines/door.rs`: `pub(crate) async fn token_for(app: &Shared, ctx: &WsCtx) -> Result<String>`
  - `server/server/src/compute/pipelines/mod.rs`: `pub mod overview;`
  - `server/server/src/compute/pipelines/api.rs`: added `overview::is_paused` and returned `schedule`, `paused`, and `owner` on definition get.
  - `specs/data/v1/openapi.yaml`:
    - `GET /api/v1/workspaces/{ws}/pipelines`
    - `GET /api/v1/workspaces/{ws}/pipelines/{id}/runs`
    - `POST /api/v1/workspaces/{ws}/pipelines/{id}/runs`
    - `POST /api/v1/workspaces/{ws}/pipelines/{id}/runs/{run}/cancel`
    - `POST /api/v1/workspaces/{ws}/pipelines/{id}/runs/{run}/steps/{step}/retry`
    - `PUT /api/v1/workspaces/{ws}/pipelines/{id}/pause`
    - `PUT /api/v1/workspaces/{ws}/pipelines/{id}/resume`

- **Decisions and why:**
  - Implemented an in-process axum fake Airflow server in integration tests to simulate Airflow's REST API (`/api/v2/dags`, `/api/v2/dags/{dag_id}`, `/api/v2/dags/{dag_id}/dagRuns`, `/api/v2/dags/~/dagRuns`, taskInstances, and clearTaskInstances) so the test suite runs hermetically and reliably without requiring an external Airflow service.
  - Handled colons in ISO 8601 timestamps within `run_key` (`{dag_run_id}:{step_id}:{try_number}`) using `key.rsplitn(3, ':')` to ensure robust `loamz_run_id` resolution for step runs.
  - Used `WsCtx` and standard `iam::require` / `iam::may` so agent token pairs (`acting_as` / `via_client`) work seamlessly across all endpoints.

- **Known limitations:**
  - Requires Airflow API server to be reachable at `app.airflow_url` with JWT authentication enabled. If Airflow is unavailable or not configured, operations return 503 Unavailable.

- **Not tested:**
  - Manual end-to-end browser execution with live Airflow web server (the automated e2e browser test handles this in integration waves, while our focused unit and integration tests fully verify the API contracts on SQLite and PostgreSQL).

- **Risks introduced:**
  - None; all new routes are scoped under `/api/v1/workspaces/{ws}/pipelines` and gated by explicit `WsCtx`, `SELECT`, and `EXECUTE` privilege checks.

- **Checks run and why:**
  - `cargo test --workspace --test it -- pipelines_overview::` on SQLite and PostgreSQL (`LOAMZ_TEST_POSTGRES_URL`) - passes all 9 tests.
  - `cargo test --workspace --test it -- pipelines::` - verified existing pipelines tests remain green.
  - `cargo test --workspace --test it -- the_routes_and_the_spec_agree` - verified OpenAPI agreement.
  - `cargo test --test layering` - verified architectural layering constraints.
  - `cargo clippy --workspace --all-targets -- -D warnings` - zero warnings.
  - `cargo fmt --all -- --check` - clean code formatting.
  - `scripts/full-check.sh --quick` - verified entire codebase.

- **Report:**
```
loamz-data full-check 2026-11-15T15:04:44Z
tree: task/cx-pipelines-api c8668df1
mode: quick
fmt                    exit 0      1s
clippy                 exit 0     26s
test-sqlite            exit 0     52s
  tests: 369 passed, 0 failed
test-postgres          exit 0     38s
  tests: 326 passed, 0 failed
web                    exit 0     23s
result: PASS  (full output: /dev/shm/tmp.8J8Cil6ty7)
```
