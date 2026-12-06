# HANDOFF: Polars only, server and SDK

- **Changed** — SQL functions bind typed arguments with the Polars SQL parser dialect, then go through normal statement authorization. The Python SDK exposes `loamz.polars.scan` and `WorkspaceHandle.table(...).scan()`. Local CSV and Parquet imports use PyIceberg. The development sample, ingestion smoke, feature smoke, browser launcher and OpenAPI descriptions use the Polars interfaces.
- **Decisions and why** — Keep the Iceberg metadata log and staged create. PyIceberg uses staged create for transactions. Staging checks CREATE TABLE before vending credentials and omits the metadata pointer until there is a committed table. Keep the filename hint because PyIceberg `StaticTable.from_metadata` accepts that format when given a table's directory. The REST scan uses the catalog's committed pointer and table-scoped credentials. [Iceberg table metadata](https://iceberg.apache.org/spec/#table-metadata) · [PyIceberg REST catalog](https://py.iceberg.apache.org/reference/pyiceberg/catalog/rest/) · [Polars Iceberg scans](https://docs.pola.rs/api/python/stable/reference/api/polars.scan_iceberg.html)
- **Known limitations** — Local file import materializes the file on the client. Volume imports run on workspace compute. A direct scan requires storage that can vend credentials and a table the caller can read directly. Tables with rules that apply to the caller remain available through governed SQL.
- **Risks introduced** — The SDK stages new tables before committing. If creation fails after an object upload, unreferenced files may remain in the staged folder. A fresh scan reads the current client token.
- **Not tested** — The combined jobs and browser smokes await integration.
- **Integration** — The converted launchers use the Nanook environment supplied to the runner. The feature smoke uses the PyIceberg seed helper owned by the jobs branch. The integrated smoke and browser runs need the statement and jobs branches together.

Code and SDK documentation changed by 239 added lines and 279 removed lines, excluding the generated lock file and handoff notes.

## Remaining tracked references on this branch

| Path | Owner |
| --- | --- |
| `server/server/src/compute/sql.rs` | Statement parser and execution rewrite, `task/data-nanook` |
| `server/server/src/governance/catalogs/policy.rs` | Policy SQL parser, `task/data-nanook` |
| `server/server/src/compute/connections/ingest_job.py` | Server-written job, `task/data-polars-jobs` |
| `server/server/src/compute/features/historical_job.py` | Server-written job, `task/data-polars-jobs` |
| `server/server/src/compute/features/materialize_job.py` | Server-written job, `task/data-polars-jobs` |
| `server/server/src/compute/import_job.py` | Server-written job, `task/data-polars-jobs` |
| `server/server/src/compute/knowledge/index_job.py` | Server-written job, `task/data-polars-jobs` |
| `server/server/src/compute/maintenance_job.py` | Server-written job, `task/data-polars-jobs` |

## Checks run

- Focused Rust integration tests for `compute:: tables:: functions::` ran under `scripts/heavy.sh` with a 120-second test limit. Result was 40 passed, 39 ignored, and zero failures. The full quick check covers the PostgreSQL versions.
- Started the development services with `deploy/dev/compose.yml` and seeded Keycloak with `deploy/dev/seed.py`. Ran the SDK suite with `LOAMZ_TEST_FUNCTIONS=1` against this branch's live server and the `task/data-nanook` runner on a private Ray head in a cgroup-limited container. It created from CSV, appended Parquet, read the filtered projection through Polars against RustFS, and returned the exact string argument containing an apostrophe and backslash from the SQL function. Result was `65 passed, 1 warning in 11.60s`. Polars reported that it used PyIceberg for scan planning with the installed extras.
- The initial quick gate flagged three Rust doc comments. Those were fixed. The shared PostgreSQL run later hit the 120-second budget with five feature tests still running. The last quick gate used a disposable PostgreSQL 17 instance on memory-backed storage, through the supported `LOAMZ_TEST_POSTGRES_URL` setting.

## Quick check report

```text
loamz-data full-check 2026-12-06T16:38:52Z
tree: task/cx-polars-only d52adea0
mode: quick
fmt                    exit 0      1s
clippy                 exit 0     61s
services               exit 0      0s
test-clean             exit 0      0s
build-tests            exit 0     55s
test-sqlite            exit 0     11s
  tests: 472 passed, 0 failed, 224 ignored (6.40s in completed suites)
test-postgres          exit 0     20s
  tests: 207 passed, 0 failed, 0 ignored (19.82s in completed suites)
web                    exit 0     14s
result: PASS  (full output: /dev/shm/tmp.5KR4wDI0t6)
```
