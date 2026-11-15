# Feature store module (branch task/cx-features)

Track: **T-SERVE** (work item; suggested hands: Codex). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
Feature views as catalog objects with offline (point-in-time) and online retrieval, run by jobs with Feast.

## Read first
`docs/proposals/0017-serving-and-features.md` (Feature store), `compute/import_job.py` and `compute/maintenance_job.py` (server-written jobs run in the sandbox), `compute/service.rs` (`submit_job`, `table_writes`), Feast's documentation (pin a version, record it in the proposal).

## You own
`server/server/src/compute/features/` (new, with server-written job scripts `materialize_job.py`, `historical_job.py`) and the `feature_view` kind in `catalogs/model.rs` and `kernel/authz.rs`. Migration 0202.

## Rules for this kind of task
Server only (Rust, `server/server/src/<area>/<feature>/` as `model.rs` pure, `service.rs`, `store.rs`, `api.rs`), plus the one `.merge` line in `lib.rs`, a migration file `server/server/migrations/<number>_<task>.sql`
(SQLite and PostgreSQL portable subset, see CLAUDE.md), paths appended to `specs/data/v1/openapi.yaml` (the spec test must agree), and focused tests in `server/server/tests/it/<feature>.rs` on SQLite and PostgreSQL
(`both!` macro as in `tests/it/pipelines.rs`). Rules: every change and its audit entry are one `Uow`; a caller who may not see a thing gets 404; rights are checked with `iam::require` / `iam::may` as the person now;
errors are problem+json; no secrets in logs. Do not edit `ai/mlflow/`, `compute/pipelines/door.rs`, `governance/workspaces/ui_session.rs`, `server/runner/`.

## Deliverables (one `- [ ]` each in `notes/cx-features-todo.md`)
1. Kind `feature_view`, definition table, validation (entities, source table, timestamp column, features and types, ttl).
2. `historical`: a job script running Feast's `get_historical_features` over the Iceberg sources through the job's table reads, writing the result with `table_writes`; `materialize`: a job running Feast materialization into the online store at `LOAMZ_DATA_FEATURE_ONLINE_URL` (the sandbox reaches it through a doorway only the lead can add: for now materialize writes through a server route `POST /api/v1/agent/features/{id}/put` the job calls with its run token; note it in the hand-off).
3. `POST /features/online`: read keys from the online store (a small Postgres table `feature_online(view_id, entity_key, values JSON, at_ms)` in that database), SELECT-checked per view.
4. Tests with a tiny source table; the Feast part is covered by one ignored test when its package is installed.

## Out of scope
The runner, the console.

## Done when
A feature view over a table materializes and its values come back from the online route; a person without SELECT cannot read them.
- `notes/cx-features-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
