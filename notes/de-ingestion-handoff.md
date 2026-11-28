# Handoff: Ingestion, rebuilt for real (`task/de-ingestion`)

## Egress Security Decision
- **Decision**: Runner-side protocol-aware egress proxy (`server/runner/src/egress.rs`) with no password inside the sandbox (rather than a pooler or one-run credential inside the sandbox), PostgreSQL-only (`mysql` removed).
- **How it works**:
  1. The server stores each connection's password in OpenBao at `connections/<workspace_id>/<name>#password` (pinned by `secret_version`) and never returns or logs it. `create` inserts the DB row first (`(workspace_id, name)` unique) before writing OpenBao so concurrent creates return `409 Conflict` instead of overwriting the winner's secret.
  2. Connections are governed with `USE_CONNECTION` via `iam::service` (`GET/PUT /api/v1/workspaces/{ws}/connections/{name}/grants`). `USE_CONNECTION` is checked at submit (`/runs` with `connections`, `/ingest`, `/schedules` with `job.connections`, `/pipelines` steps) and re-checked at lease as the person (including token narrowing and delegated identities). Members without `USE_CONNECTION` or non-admins hitting admin connection endpoints receive `404` (never `403`).
  3. When leasing a run that declares `connections`, the server resolves the password from OpenBao into `Lease.egress` (`[{name, host, port, kind, database, username, password, tls_mode, ca_pem, allowed_hosts}]`). `run_view` and the sandbox never receive `Lease.egress` or the password.
  4. The runner opens one Unix domain socket per declared connection at `/inputs/egress/<name>.sock` (mounted into gVisor with `--host-uds=open`; the sandbox still has no network).
  5. On each connection to `<name>.sock`, `egress.rs` resolves `host:port` once via `lookup_host` and connects directly to the validated `SocketAddr` (preventing DNS rebinding). Link-local (`169.254.0.0/16`, `fe80::/10`), `0.0.0.0/8`, unspecified, multicast, and their `::ffff:` / NAT64 (`64:ff9b::/96`, `64:ff9b:1::/48`) forms are unconditionally refused even if listed in `allowed_hosts`. Loopback/private/CGNAT ranges are refused unless explicitly listed by an admin in `allowed_hosts`.
  6. Upstream connections speak TLS (`rustls` + `webpki-roots` + optional custom `ca_pem`), verifying certificate chain and hostname. Plaintext (`tls_mode = "disable"`) is allowed only when an admin sets it on a private/loopback address; cleartext password authentication is refused whenever TLS is not active.
  7. For Postgres (`AuthenticationOk`, `Cleartext` over TLS only, `SCRAM-SHA-256` with `OsRng` 18-byte random client nonce and `constant_time_eq` verification of `v=` in `AuthenticationSASLFinal`), `egress.rs` rewrites `StartupMessage` `user`/`database` and performs authentication against upstream using `grant.username`/`grant.password`, returning `AuthenticationOk` to the sandbox.
  8. Limits enforced per run: `10s` connect timeout, `64` max open sockets (`Semaphore`), `256 MiB` max bidirectional bytes (`AtomicU64`), and `EgressDoors::close()` on lease end aborts all tasks and unlinks all sockets.
  9. `POST /connections/{name}/test` audits `workspace.connection.test` in `Uow`.

## Verification Summary

- **`scripts/full-check.sh --quick` on commit `094ad784`** (exit `0`):
  - `fmt`: `exit 0`
  - `clippy`: `exit 0`
  - `services`: `exit 0`
  - `build-tests`: `exit 0`
  - `test-sqlite`: `exit 0` (`446 passed, 0 failed`)
  - `test-postgres`: `exit 0` (`417 passed, 0 failed`)
  - `web`: `exit 0` (`tsc --noEmit` + `vitest run`: 12 files, 137 tests passed)
- **`loamz-runner` egress unit & gVisor tests** (exit `0`, with `LOAMZ_RUNSC=$HOME/.cache/loamz/runsc LOAMZ_ROOTFS=$HOME/.cache/loamz/rootfs LOAMZ_PLATFORM=ptrace LOAMZ_ROOTLESS=1`):
  - `egress::tests::address_rules_table` passed (table-driven check of link-local, `0.0.0.0/8`, `::ffff:`, NAT64, private/loopback rules).
  - `egress_door_reaches_declared_postgres_and_nothing_else` passed against `127.0.0.1:55434`.
  - `egress_door_speaks_tls_upstream_and_verifies_custom_ca` passed against a `tokio_rustls::TlsAcceptor` upstream with a CA-signed leaf cert (`ca_pem` verified inside gVisor).
- **`scripts/ingest-smoke.py`** (exit `0`):
  ```text
  1. Creating throwaway Postgres database ingest_smoke_1283484 on 127.0.0.1:55434...
  2. Starting isolated loamz-data server on port 45673...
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

## Console & API Action Table (`ana` and `bob`, Playwright)

| Role | Action | Result | Notes |
|---|---|---|---|
| `ana` (admin) | Settings -> **Connections** -> Add & test `pg_ui` | Pass | `mysql` absent; created `pg_ui` (`tls_mode: disable`, `127.0.0.1:55434`); **Test** returned `Connected` |
| `ana` (admin) | Jobs -> **Ingest data** -> **From a database** | Pass | `pg_ui` visible; `mysql` absent; `New table`/`Append`/`Replace`/`Merge` modes rendered |
| `bob` (member, no grant) | Settings | Pass | Rendered `"Only admins can change this"`; no **Connections** admin link |
| `bob` (member, no grant) | Jobs -> **Ingest data** -> **From a database** | Pass | `pg_ui` hidden from connection picker; `404` on `/runs` with `connections`, `/ingest`, `/schedules` in integration tests |
| `bob` (with `USE_CONNECTION`) | Jobs -> **Ingest data** -> **From a database** | Pass | `pg_ui` visible after `PUT /connections/pg_ui/grants`; revoking between submit and lease stops the run |

## Uncommitted External Repo Change
- `../loamz-deploy/roles/openbao/files/policies/server-approle.hcl` contains the OpenBao policy change for `secret/data/connections/*` and was intentionally left uncommitted in `../loamz-deploy`.

## What Could Not Be Checked
- **Pipeline `ingest` step runtime dispatch**: `StepKind::Ingest` validation and `pipelines/model.rs` unit tests passed, and `POST /ingest` + `lineage` passed end-to-end, but a full Airflow-dispatched pipeline containing an `ingest` step was not run against Airflow.
- **Full `scripts/full-check.sh` (non-`--quick`)**: `scripts/full-check.sh --quick` passed on `094ad784`; the slower full `e2e-run.sh` suite was not run.
