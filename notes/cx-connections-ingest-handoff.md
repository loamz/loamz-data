# HANDOFF: cx-connections-ingest

- **Changed:**
  - Added `connections` table schema in `server/server/migrations/0301_connections.sql` (portable SQLite and PostgreSQL).
  - Implemented `server/server/src/compute/connections/`:
    - `model.rs`: Connection kinds (`postgres`, `mysql`, `http`, `s3`, `sheets`), `Connection`, `SaveConnectionRequest`, `ConnectionTestResult`, `IngestSource`, `IngestRequest`.
    - `store.rs`: SQL queries supporting generic `Executor<'e, Database = sqlx::Any>` for safe transactions.
    - `service.rs`: Admin authorization (audited 404 for non-admins), OpenBao vault secret storage by reference (`connections/{ws}/{name}`), connection CRUD, connection test runner (`test_job.py`), and ingest job runner (`ingest_job.py`).
    - `api.rs`: HTTP routes for `/connections`, `/connections/{name}`, `/connections/{name}/test`, and `/ingest`.
    - `test_job.py` & `ingest_job.py`: Job scripts using Unix socket egress interface and table registration.
  - Added egress support to compute job submission and agent lease:
    - Job spec carries `egress: [{connection: name}]`.
    - Lease carries `egress: [{name, host, port, kind}]`.
  - Added pipeline step kind `ingest` in `server/server/src/compute/pipelines/`:
    - Steps with `kind: ingest` validate connection and source, and dispatch to `connections::service::submit_ingest`.
  - Added OpenAPI specs for connections and ingest in `specs/data/v1/openapi.yaml`.
  - Added 5 integration tests in `server/server/tests/it/connections.rs` covering CRUD, vault secret isolation, egress lease, test connection run, pipeline step dispatch, and fake egress Unix socket server creating Iceberg tables.

- **Decisions and why:**
  - **404 for Non-Admins:** Per project rules, unauthorized users receive 404 rather than 403 when trying to access or list connections, with the refusal recorded via `workspaces::service::deny` in audit.
  - **Secrets by Reference:** Connection credentials are never stored in the database or returned in API responses; they are written to OpenBao vault under `connections/{ws}/{name}` and referenced by path and version.
  - **Egress Unix Socket Protocol:** Sandboxed jobs connect to local Unix domain sockets at `unix:///egress/<name>.sock` (dev/test override: `LOAMZ_EGRESS_SOCKET`). The runner egress door proxy terminates the Unix domain socket and forwards traffic to `<host>:<port>` while injecting credentials from the lease. Sandboxed code never handles external routing or plain-text secrets.
  - **Empty Volume Exemption for Egress Jobs:** Normal jobs require output volumes or table writes. Connection tests and network jobs with `!req.egress.is_empty()` are permitted without output volume requirements.

- **Known limitations:**
  - The egress door implementation on the runner daemon (`server/runner/`) is owned by the lead. The server and job contracts adhere strictly to the written interface and pass with fake egress servers.
  - Ingestion job script (`ingest_job.py`) loads parquet batches into DuckDB and calls `loamz_doors` table writing.

- **Not tested:**
  - Live runner door network interception (out of scope for server; tested with local fake Unix socket server).

- **Risks introduced:**
  - Deleting a connection deletes the secret version in Vault if available. Any active or scheduled jobs referencing that connection will fail at lease time if the connection no longer exists.

- **Checks run and why:**
  - `cargo fmt --check`: Passed.
  - `scripts/heavy.sh cargo clippy --workspace --all-targets -- -D warnings`: Passed.
  - `scripts/heavy.sh cargo test --workspace`: Passed (389 tests passed, 0 failed).
  - `scripts/heavy.sh cargo test --workspace --test it -- --include-ignored`: Passed (339 tests passed on PostgreSQL dev container, 0 failed).
  - `cargo test --test layering`: Passed.
  - `cargo test --test it -- the_routes_and_the_spec_agree`: Passed.

- **Report:**
  - All Rust unit, layering, integration, and contract tests pass on both SQLite and PostgreSQL.

// WIRE: .merge(compute::connections::api::routes()) in server/server/src/lib.rs
// WIRE: pub mod connections; in server/server/src/compute/mod.rs
// WIRE: pub egress: Vec<JobEgress> in compute::service::JobRequest
// WIRE: pub egress: Vec<LeaseEgress> in compute::service::Lease
// WIRE: StepKind::Ingest and connection/source fields in compute::pipelines::model::Step
// WIRE: dispatch for StepKind::Ingest in compute::pipelines::service::run_step
// WIRE: /connections, /connections/{name}, /connections/{name}/test, /ingest in specs/data/v1/openapi.yaml
