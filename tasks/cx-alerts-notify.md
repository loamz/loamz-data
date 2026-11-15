# Alerts and the shared notifier (branch task/cx-alerts-notify)

Track: **T-DATA** (work item; suggested hands: Codex). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
Alerts on queries with webhook and email notifications, and one notifier that jobs, schedules and pipelines reuse.

## Read first
`docs/proposals/0019-bi-alerts-quality.md` (Alerts), `server/server/src/governance/lifecycle/service.rs` (`deliver_alert`, `webhook_client`, schedule firing, `run_schedule`), `work/queries/`.

## You own
`server/server/src/work/alerts/` (new; `notify.rs` is the shared notifier). Migration 0104. You may move `webhook_client`/`deliver_alert` out of `lifecycle/service.rs` into `work/alerts/notify.rs`: the lead resolves layering (notify must sit below lifecycle in the order; add `alerts` to `tests/layering.rs`).

## Rules for this kind of task
Server only (Rust, `server/server/src/<area>/<feature>/` as `model.rs` pure, `service.rs`, `store.rs`, `api.rs`), plus the one `.merge` line in `lib.rs`, a migration file `server/server/migrations/<number>_<task>.sql`
(SQLite and PostgreSQL portable subset, see CLAUDE.md), paths appended to `specs/data/v1/openapi.yaml` (the spec test must agree), and focused tests in `server/server/tests/it/<feature>.rs` on SQLite and PostgreSQL
(`both!` macro as in `tests/it/pipelines.rs`). Rules: every change and its audit entry are one `Uow`; a caller who may not see a thing gets 404; rights are checked with `iam::require` / `iam::may` as the person now;
errors are problem+json; no secrets in logs. Do not edit `ai/mlflow/`, `compute/pipelines/door.rs`, `governance/workspaces/ui_session.rs`, `server/runner/`.

## Deliverables (one `- [ ]` each in `notes/cx-alerts-notify-todo.md`)
1. Notifier: `Notify::send(app, kind, target, payload)` for `webhook` (existing private-address checks, secret reference from the vault) and `email` (SMTP URL from the settings reference `LOAMZ_DATA_SMTP_URL_REF`; a fake mail server in tests, `lettre` or hand-rolled SMTP, your choice, open-source crate), with retry and the alert-row bookkeeping of lifecycle moved onto it.
2. Alerts: table, service (create, update, delete, pause, resume, check now, history), routes of the proposal, firing from the schedule worker's tick (a new task kind or its own loop in `work_forever`), ownership and sharing rules, rights rechecked at each check, pause on lost access.
3. State-change notifications only (ok to triggered); history rows with value and verdict.
4. Tests: condition operators, state change notification once, lost access pauses, webhook private address refused, email sent to the fake server.

## Out of scope
The console, Superset.

## Done when
An alert on a query fires once when its condition becomes true and says so to a webhook and an address.
- `notes/cx-alerts-notify-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
