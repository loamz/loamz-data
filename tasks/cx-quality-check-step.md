# Data-quality check step (branch task/cx-quality-check-step)

Track: **T-DATA** (work item; suggested hands: Codex). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
Pipelines can check data: a `check` step that fails or warns, and results a table page can show.

## Read first
`docs/proposals/0019-bi-alerts-quality.md` (Data quality), `server/server/src/compute/pipelines/{model,service,store}.rs`, `compute/service.rs` (`submit_sql`, `wait`).

## You own
`server/server/src/compute/pipelines/{model,service}.rs` (add the `check` kind: nobody else edits these this wave), `compute/pipelines/quality.rs` (new). Migration 0105.

## Rules for this kind of task
Server only (Rust, `server/server/src/<area>/<feature>/` as `model.rs` pure, `service.rs`, `store.rs`, `api.rs`), plus the one `.merge` line in `lib.rs`, a migration file `server/server/migrations/<number>_<task>.sql`
(SQLite and PostgreSQL portable subset, see CLAUDE.md), paths appended to `specs/data/v1/openapi.yaml` (the spec test must agree), and focused tests in `server/server/tests/it/<feature>.rs` on SQLite and PostgreSQL
(`both!` macro as in `tests/it/pipelines.rs`). Rules: every change and its audit entry are one `Uow`; a caller who may not see a thing gets 404; rights are checked with `iam::require` / `iam::may` as the person now;
errors are problem+json; no secrets in logs. Do not edit `ai/mlflow/`, `compute/pipelines/door.rs`, `governance/workspaces/ui_session.rs`, `server/runner/`.

## Deliverables (one `- [ ]` each in `notes/cx-quality-check-step-todo.md`)
1. Model: kind `check` with `sql`, `expect {column, op, value}`, `on_fail`; validation limits and the Airflow file (unchanged: the file never holds the statement).
2. Dispatch: run the statement as the owner like a `sql` step, wait for the result (up to the step timeout), evaluate, record `quality_results`, fail or warn. Because the operator waits on run state, a failing check must make the Loamz run itself `failed` with a clear message, or the dispatcher returns a `warn` state the operator treats as success: choose and document.
3. Route `GET /api/v1/workspaces/{ws}/tables/{id}/quality` (checks that name the table in their statement, latest result each plus the last 30), SELECT on the table.
4. Unit tests for the model; integration tests for pass, fail, warn.

## Out of scope
The door, the operator (the lead edits `deploy/airflow/` if the state handshake needs it: say so in the hand-off).

## Done when
A pipeline with a failing check fails at that step; a warn check does not stop the run; the table route shows both.
- `notes/cx-quality-check-step-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
