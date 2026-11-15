# HANDOFF: cx-alerts-notify

- **Changed:**
  - `server/server/src/work/alerts/model.rs`: Alert definitions, draft validation, pure condition evaluation (`>`, `>=`, `<`, `<=`, `==`, `!=`, `rows_exist`, `no_rows`), and cron/interval cadence calculation.
  - `server/server/src/work/alerts/notify.rs`: Shared notifier `Notify::send(app, kind, target, payload)` for `webhook` (private address checks, vault secret reference, idempotent headers) and `email` (SMTP URL via `LOAMZ_DATA_SMTP_URL_REF`/`LOAMZ_DATA_SMTP_URL`, async SMTP sender with EHLO/AUTH/MAIL/RCPT/DATA), plus lifecycle schedule alert delivery helper.
  - `server/server/src/work/alerts/store.rs`: SQL queries for alerts and alert history on SQLite and Postgres.
  - `server/server/src/work/alerts/service.rs`: Alert lifecycle (create, get, list, update, delete, pause, resume, check now, history, schedule worker tick), rights recheck on each check, pause on lost access, and state-change notification (ok to triggered).
  - `server/server/src/work/alerts/api.rs`: REST routes for alert management, manual check, pause, resume, and history.
  - `server/server/migrations/0104_cx_alerts_notify.sql`: Migration 0104 adding `alerts` and `alert_history` tables and indexes.
  - `server/server/src/governance/lifecycle/service.rs`: Delegated alert delivery and webhook parsing to `alerts::notify`, and added `alerts::service::tick` to `run_once`.
  - `specs/data/v1/openapi.yaml`: Appended routes for alerts, verified by OpenAPI contract test.
  - `server/server/tests/it/alerts.rs`: Comprehensive integration tests covering condition operators, state change notification once, lost access pause, private IP rejection, and email delivery to a fake SMTP server.

- **Decisions and why:**
  - Used an asynchronous hand-rolled SMTP implementation (`tokio::net::TcpStream` with buffered I/O) in `notify.rs` rather than adding new external crates to keep the dependency tree minimal, deterministic, and fully compatible with the offline dev build environment.
  - Alert execution reuses `compute::submit_sql` and `compute::wait`, ensuring queries run strictly under the owner's active identity, workspace standing, and row/column security policies.
  - Condition evaluation extracts column values case-insensitively from the first row and evaluates numeric or string comparison cleanly.
  - In `lifecycle::run_once`, `alerts::service::tick` is invoked alongside schedule tick so background runs and tests advance due alerts synchronously without extra worker threads.

- **Known limitations:**
  - Condition evaluation evaluates the first row of query results; multiple rows beyond row 0 are ignored except for `rows_exist` and `no_rows` count checks.
  - State-change notifications fire on transitions to `triggered`; returning to `ok` updates the verdict and history without triggering an email or webhook.

- **Not tested:**
  - Real external SMTP servers with STARTTLS (tested hermetically with our fake SMTP server).

- **Risks introduced:**
  - Low; alerts sit cleanly in `work/alerts/` below lifecycle in the service layering order, and migrations are isolated in 0104.

- **Checks run and why:**
  - `cargo check --workspace` and `cargo clippy --workspace --all-targets`: Verified clean compilation and strict lint conformance.
  - `cargo test --lib`: Verified all 184 workspace unit tests, including alert model and condition operators.
  - `cargo test --test layering`: Verified that models are pure, store isolation is respected, Data depends on no Agents code, and service layering order holds with `alerts`.
  - `cargo test --workspace --test it -- the_routes_and_the_spec_agree`: Verified OpenAPI spec contract.
  - `cargo test --workspace --test it -- alerts::`: Verified all 5 SQLite integration tests for alerts and notifications.
  - `cargo test --workspace --test it -- schedules::`: Verified 15 existing schedule tests continue to pass.
  - `scripts/full-check.sh --quick`: Ran full workspace quick check, passing fmt, clippy, test-sqlite (378 tests), test-postgres (338 tests), and web (13s).

- **WIRE:**
  - `server/server/src/lib.rs`: `.merge(work::alerts::api::routes())`
  - `server/server/src/work/mod.rs`: `pub mod alerts;`
  - `server/server/tests/layering.rs`: `"alerts",` in `order`
  - `server/server/tests/it/main.rs`: `mod alerts;`
  - `specs/data/v1/openapi.yaml`: `# Alerts and notify (cx-alerts-notify)` with 6 route blocks right before `components:`

- **Report:**
```
loamz-data full-check 2026-11-15T16:17:56Z
tree: task/cx-alerts-notify 1301d567
mode: quick
fmt                    exit 0      0s
clippy                 exit 0      1s
test-sqlite            exit 0      6s
  tests: 378 passed, 0 failed
test-postgres          exit 0     41s
  tests: 338 passed, 0 failed
web                    exit 0     13s
result: PASS  (full output: /dev/shm/tmp.ZAOQLiLlba)
```
