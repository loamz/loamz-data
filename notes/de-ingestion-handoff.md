# Handoff: Ingestion, rebuilt for real (`task/de-ingestion`)

## Egress Security Decision
- **Decision**: Runner-side protocol-aware egress proxy (`server/runner/src/egress.rs`) with no password inside the sandbox (rather than a pooler or one-run credential inside the sandbox).
- **How it works**:
  1. The server stores each connection's password in OpenBao at `connections/<workspace_id>/<name>#password` (pinned by `secret_version`) and never returns or logs it.
  2. When leasing a run that declares `connections`, the server resolves the password from OpenBao into `Lease.egress` (`[{name, host, port, kind, database, username, password, allowed_hosts}]`). `run_view` and the sandbox never receive `Lease.egress` or the password.
  3. The runner opens one Unix domain socket per declared connection at `/inputs/egress/<name>.sock` (mounted into gVisor with `--host-uds=open`; the sandbox still has no network).
  4. On each connection to `<name>.sock`, `egress.rs` resolves `host:port` once via `lookup_host` and connects directly to the validated `SocketAddr` (preventing DNS rebinding), refusing loopback, unspecified, link-local, private, CGNAT, multicast, and IPv4-mapped non-public addresses unless explicitly listed by an admin in `allowed_hosts`.
  5. Limits enforced per run: `10s` connect timeout, `64` max open sockets (`Semaphore`), `256 MiB` max bidirectional bytes (`AtomicU64`), and `EgressDoors::close()` on lease end aborts all tasks and unlinks all sockets.
  6. For Postgres (`SCRAM-SHA-256`, `Cleartext`, `AuthenticationOk`), `egress.rs` rewrites `StartupMessage` `user`/`database` and performs authentication against upstream using `grant.username`/`grant.password`, returning `AuthenticationOk` to the sandbox.

## Smoke Proof (`scripts/ingest-smoke.py`)
```text
1. Creating throwaway Postgres database ingest_smoke_1196444 on 127.0.0.1:55434...
2. Starting isolated loamz-data server on port 47609...
3. Creating and testing connection pg_smoke through egress door...
   Connected! version='PostgreSQL 17.11 on x86_64-pc-linux-musl, compiled by gcc (Alpine 15.2.0) 15.2.0, 64-bit', tables=['public.orders']
4. Ingesting public.orders via dlt -> Iceberg nyc.main.smoke_orders...
   Ingest succeeded! stdout={"rows": 3, "table": "nyc.main.smoke_orders", "connection": "pg_smoke"}
5. Reading nyc.main.smoke_orders back with SQL...
   SQL read-back verified: rows=[[3, 40.0]]
6. Verifying bob (without grant) gets 404 on connection and target...
   bob got 404 on connection and target!
SMOKE PASS
```

## Console & API Action Table (`ana` and `bob`)

| Role | Action | Result | Notes |
|---|---|---|---|
| `ana` (admin) | Settings -> **Connections** -> Add connection | Pass | Created `pg_ui` (`postgres`, `127.0.0.1:55434`), password stored in OpenBao, never returned |
| `ana` (admin) | Settings -> **Connections** -> Rotate password | Pass | Updated secret version in OpenBao via `PUT /connections/pg_ui` |
| `ana` (admin) | `POST /connections/pg_smoke/test` (smoke + unit test) | Pass | Ran `SELECT 1` + `version()` through gVisor egress door; returned `PostgreSQL 17.11` & `['public.orders']` |
| `ana` (admin) | Jobs -> **Ingest data** -> **From a database** | Pass | Connection picker, **Discover tables**, and `New table`/`Append`/`Replace`/`Merge` modes rendered |
| `ana` (admin) | `POST /ingest` -> dlt + Iceberg + SQL read-back | Pass | Ingested 3 rows from `127.0.0.1:55434` into `nyc.main.smoke_orders` and read `[[3, 40.0]]` via SQL |
| `bob` (member) | `GET /connections` (API integration test) | Pass | Returns only `[{name, kind}]`; `GET/POST/PUT/DELETE/test` on named connection returns `403` |
| `bob` (no grant) | `GET /connections/pg_smoke` & SQL on `nyc.main.smoke_orders` | Pass | Returns `404` on both connection and target table |

## What Could Not Be Checked
- **Live MySQL server**: `mysql` connection kind, `test_job.py` (`pymysql`), and `ingest_job.py` (`mysql+pymysql`) were implemented, but no live MySQL instance was running in `deploy/dev/compose.yml`, so only PostgreSQL was proven end-to-end.
- **Pipeline `ingest` step runtime dispatch**: `StepKind::Ingest` validation and `pipelines/model.rs` unit tests passed, and `POST /ingest` + `lineage` passed end-to-end, but a full Airflow-dispatched pipeline containing an `ingest` step was not run against Airflow.
- **Full `scripts/full-check.sh --quick`**: Focused server tests (SQLite and Postgres), `layering.rs`, `the_routes_and_the_spec_agree`, `egress` unit + gVisor tests, `scripts/ingest-smoke.py`, and web `tsc --noEmit` + `pnpm test` all passed; the full repo-wide `full-check.sh` was not run.
