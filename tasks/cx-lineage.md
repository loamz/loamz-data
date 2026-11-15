# Lineage edges and route (branch task/cx-lineage)

Track: **T-DATA** (work item; suggested hands: Codex). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
Record where tables come from and go to, and answer a lineage query without leaking objects the caller may not see.

## Read first
`docs/proposals/0020-notebooks-ingestion-lineage.md` (Lineage), `server/server/src/compute/sql.rs` (tables a statement reads), `compute/service.rs` (`complete`, `submit_job`, `submit_import`, `ScheduledMaintenance`), `compute/pipelines/service.rs`.

## You own
`server/server/src/governance/lineage/` (new; place it after `catalogs` in the service order and add it to `tests/layering.rs`'s order list: this is your one edit there). Migration 0103.

## Rules for this kind of task
Server only (Rust, `server/server/src/<area>/<feature>/` as `model.rs` pure, `service.rs`, `store.rs`, `api.rs`), plus the one `.merge` line in `lib.rs`, a migration file `server/server/migrations/<number>_<task>.sql`
(SQLite and PostgreSQL portable subset, see CLAUDE.md), paths appended to `specs/data/v1/openapi.yaml` (the spec test must agree), and focused tests in `server/server/tests/it/<feature>.rs` on SQLite and PostgreSQL
(`both!` macro as in `tests/it/pipelines.rs`). Rules: every change and its audit entry are one `Uow`; a caller who may not see a thing gets 404; rights are checked with `iam::require` / `iam::may` as the person now;
errors are problem+json; no secrets in logs. Do not edit `ai/mlflow/`, `compute/pipelines/door.rs`, `governance/workspaces/ui_session.rs`, `server/runner/`.

## Deliverables (one `- [ ]` each in `notes/cx-lineage-todo.md`)
1. `lineage_edges` table and `record(...)` called from run completion (one transaction with the final state): SQL runs (tables read, and the target of CTAS/INSERT if the statement has one), jobs (`reads` and `table_writes`), imports (volume file to table), maintenance (none).
2. Pipeline edges: a pipeline's steps contribute their edges with `via` = the pipeline (record from the run's spec; a hook for the step runs: read `pipeline_step_runs`).
3. `GET /securables/{id}/lineage?direction&depth` with the visibility rule (nodes the caller may not BROWSE are dropped with their edges; depth capped at 5, 200 nodes).
4. Drop and erase: edges of a dropped securable are removed with it (hook into `forget_securable`).
5. Tests: two people, a table only one may see in a chain a to b to c: the other sees a to c cut at b (nothing leaks).

## Out of scope
Column-level lineage, the console.

## Done when
The chain test; a statement that reads two tables and writes one records both edges once.
- `notes/cx-lineage-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
