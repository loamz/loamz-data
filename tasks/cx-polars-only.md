# Polars is the only engine: server and SDK (branch task/cx-polars-only)

Base: `git worktree add ../loamz-data-cx-polars-only -b task/cx-polars-only task/data-no-modal` (not `main`: Modal is already removed there).
Hand: Codex. The standing rules are in `tasks/README.md`.

## Goal
Loamz Data has one query engine, Polars (`pl.sql` / `pl.SQLContext`, run on Polars Nanook), the way Databricks has Spark. Nothing in the
server or the Python SDK writes, parses or calls DuckDB afterwards, and the code is smaller for it.

## Contract (final, do not redesign)
- Owner decision, 2026-12-06: Polars only. DuckDB is removed, not kept beside it. A statement Polars SQL cannot run is a gap we fix,
  never a reason to keep DuckDB. Iceberg stays the table format (Polars reads it with `pl.scan_iceberg`, writes through pyiceberg).
- Proven recipe for clients: `pyiceberg.catalog.load_catalog(type="rest", uri="<server>/api/v1/workspaces/<ws>/iceberg",
  warehouse="<catalog name>", token="<token>")`, then `pl.scan_iceberg("<schema>.<table>", catalog=IcebergCatalogConfig.from_catalog(cat))`.
  The catalog vends short-lived S3 credentials per table in `loadTable`.
- Polars SQL already runs Superset's queries (time grains `date_trunc('<unit>', CAST(col AS TIMESTAMP))`, three-part names, CTEs,
  windows, LIMIT/OFFSET).

## Others are doing (do not edit)
- `task/data-nanook`: the statement path (runner `NanookExecutor`, `server/worker`, `run_sql.py`, `loamz_sql.py`, `compute/sql.rs`,
  `governance/catalogs/policy.rs`) and the build tooling tied to the DuckDB worker (Makefile, CI DuckDB steps, `scripts/fetch-duckdb.sh`,
  `scripts/package-agent.sh`, `deploy/agent/install.sh`, `scripts/full-check.sh`, `bench/`).
- `task/data-polars-jobs`: the server-written jobs (`compute/**/*_job.py`), `server/runner/rootfs`, `server/runner/src/sandbox/loamz_doors.py`
  and `loamz_pkg.py`, and the seed scripts (`iceberg_seed.py`, `sample_data.py`, `nyc_week.py`, `e2e-seed.py`, `compute-smoke.py`).
- `task/ag-polars-only`: web and docs.

## You own these paths
- `server/server/src/compute/functions/` (SQL functions: bodies parsed and run as Polars SQL; `bind.rs` stops using `DuckDbDialect`).
- `server/server/src/storage/tables/` (the Iceberg catalog: keep what the Iceberg spec asks for; delete code that exists only for a DuckDB
  quirk once you have checked pyiceberg and Polars do not need it; comments and test fixtures say Polars/pyiceberg, not DuckDB).
- `server/server/src/compute/service.rs` and `server/server/tests/it/compute.rs`: DuckDB mentions only (the statement code is `task/data-nanook`'s).
- `sdk/` (the Data SDK): delete `src/loamz/duck.py` and its tests; add the Polars way to read a table (`loamz.polars.scan("<catalog>.<schema>.<table>")`
  returning a `LazyFrame` through the catalog with the client's token), extras in `pyproject.toml`, README; `src/loamz/sqlalchemy/superset.py`
  comment says Polars SQL. Strict typing, no `Any` in new code.
- `scripts/ingest-smoke.py`, `scripts/features-smoke.py`, `scripts/dev-sample.py`, `scripts/e2e-run.sh`: DuckDB out, Polars/pyiceberg in.
- `specs/data/v1/openapi.yaml`: text that names DuckDB (keep the route/spec test passing).

## Deliverables (one `- [ ]` each in `notes/cx-polars-only-todo.md`)
1. SQL functions on Polars SQL, with a test that defines one and runs it in a statement.
2. Table catalog code and comments: DuckDB-only quirks removed after checking, fixtures and comments say pyiceberg/Polars.
3. SDK: `duck.py` gone, `loamz.polars.scan` added and tested against the dev stack (`deploy/dev/compose.yml`, `seed.py`, the server).
4. The four scripts and the spec text.
5. `grep -rniE 'duckdb' server/server sdk specs scripts/{ingest-smoke.py,features-smoke.py,dev-sample.py,e2e-run.sh}` prints nothing,
   or each remaining hit is listed in the handoff with its reason.

## Out of scope
The statement executor, the jobs, the sandbox image, the console and the docs (see "Others are doing").

## Done when
- Focused tests: `scripts/heavy.sh cargo test --workspace --test it -- compute:: tables::` and the SDK tests, then `scripts/full-check.sh --quick` once.
- `notes/cx-polars-only-handoff.md` from `tasks/HANDOFF.template.md`, listing lines of code removed and added.
