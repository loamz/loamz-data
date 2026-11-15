# HANDOFF: cx-quality-check-step

- **Changed:**
  - `server/server/src/compute/pipelines/model.rs`: added `StepKind::Check`, `Expect`, `ExpectOp` (`==`, `!=`, `>`, `>=`, `<`, `<=`, `rows_exist`, `no_rows`), `OnFail` (`fail`, `warn`), pure `Expect::evaluate()`, updated validation to enforce limits per step kind, and verified Airflow file generation outputs only structure without SQL statements.
  - `server/server/src/compute/pipelines/service.rs`: updated step dispatching and submission to execute `check` step SQL like a `sql` step, track pending check evaluations in `quality_pending`, evaluate expectations upon completion, persist results into `quality_results`, and fail or warn accordingly.
  - `server/server/src/compute/pipelines/store.rs`: added helpers for tracking pending checks and recording finished quality check results with idempotency.
  - `server/server/src/compute/pipelines/quality.rs`: new module implementing `GET /api/v1/workspaces/{ws}/tables/{id}/quality` returning matching checks that name the table in their statement with their latest result and recent history (up to 30 items), guarded by `SELECT` privilege on the table.
  - `server/server/migrations/0105_cx_quality_check_step.sql`: migration creating `quality_results` and `quality_pending` tables with unique constraint on `(pipeline_id, run_key)`.
  - `server/server/src/lib.rs`: merged quality routes.
  - `specs/data/v1/openapi.yaml`: documented `/api/v1/workspaces/{ws}/tables/{id}/quality`.
  - `server/server/tests/it/quality.rs`: integration tests on SQLite and PostgreSQL covering pass, fail, warn scenarios, Airflow status handshake, and table quality route permissions.

- **WIRE:**
  - `server/server/src/lib.rs`: line 39 `.merge(compute::pipelines::quality::routes())`
  - `specs/data/v1/openapi.yaml`: line 3265 `GET /api/v1/workspaces/{ws}/tables/{id}/quality`
  - `server/server/src/compute/pipelines/mod.rs`: line 8 `pub mod quality;`
  - `server/server/tests/it/main.rs`: line 17 `mod quality;`

- **Decisions and why:**
  - Run state on failure vs warn: The existing Airflow operator (`deploy/airflow/loamz_airflow/operators.py`) polls `GET /api/v1/airflow/steps/{run_id}` until `finished` and raises `LoamzStepFailed` when `state != "succeeded"`. To work seamlessly with the operator without requiring changes to Airflow operator deployment, a failing check with `on_fail: "fail"` transitions the underlying Loamz run to `failed` with a descriptive error message (`quality check '<id>' failed: expected <col> <op> <expected>, got <actual>`). A check with `on_fail: "warn"` preserves `succeeded` run state while recording `passed = 0` in `quality_results`, enabling the pipeline run to proceed while recording the warning.
  - On-demand and background evaluation: `evaluate_check` evaluates when the step run reaches terminal state. It is invoked both when Airflow polls `service::status` and when `table_quality` queries the table, ensuring zero delay and idempotency across restarts via `quality_pending`.

- **Known limitations:**
  - Table name resolution matches relations identified by DuckDB SQL parser in `compute::sql::analyze` matching `[catalog, schema, table]`. Statements referencing views or CTEs outside the catalog will not associate with the underlying catalog tables unless directly parsed as catalog relations.

- **Not tested:**
  - Live Airflow container execution end-to-end; tested via the operator HTTP API protocol matching `loamz_airflow.operators.LoamzStep` across SQLite and PostgreSQL.

- **Risks introduced:**
  - None; check step dispatch reuses the proven SQL run executor and sandbox doors. Failing checks mark the step run `failed` which triggers task failure in Airflow as designed.

- **Checks run and why:**
  - `cargo test -p loamz-data-server --lib compute::pipelines::model::`: verified unit tests for model validation and pure evaluation across all comparison operators.
  - `cargo test --test it -- quality::`: verified pass, fail, warn behaviors, status polling, and table quality permissions on SQLite.
  - `LOAMZ_TEST_POSTGRES_URL=... cargo test --test it quality::pipeline_quality_check_pass_fail_and_warn::postgres -- --ignored`: verified quality tests on real PostgreSQL container.
  - `cargo test --test it -- the_routes_and_the_spec_agree`: verified openapi router sync.
  - `cargo test --test layering`: verified strict layering and pure model boundaries.
  - `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings`: passed cleanly with zero warnings.
  - `scripts/full-check.sh --quick`: comprehensive quick test on committed tree.

- **Report:**
```
loamz-data full-check 2026-11-15T15:39:27Z
tree: task/cx-quality-check-step a5d48cf4
mode: quick
fmt                    exit 0      0s
clippy                 exit 0     10s
test-sqlite            exit 0      6s
  tests: 371 passed, 0 failed
test-postgres          exit 0     48s
  tests: 328 passed, 0 failed
web                    exit 0      9s
result: PASS  (full output: /dev/shm/tmp.D2ucPV02DU)
```
