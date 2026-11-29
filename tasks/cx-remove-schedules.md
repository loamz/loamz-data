# One place for scheduled work: remove `/schedules` (server), 2026-11-29

The owner approved deleting the old schedules. Pipelines replace them. Work in **loamz-data**, in a new worktree from `main`
(`../loamz-data-schedules`, branch `task/cx-schedules`). Edit only `server/`, `specs/`, `deploy/airflow/`, `scripts/`, `docs/`, `docs-site/`;
**never `web/`** (the lead does the console). Do not start, stop or kill a running service. Build through `scripts/heavy.sh`. Read `CLAUDE.md`.
Nothing is deployed: no back-compat, no data migration of old schedules; a new migration drops their tables.

## 1. Give pipelines what only schedules can do (commit first)
Read `governance/lifecycle/service.rs` (`ScheduleDraft`, `run_schedule`, `ingest_new_files`) and `compute/pipelines/model.rs`.
- Step kind **`ingest_files`**: `volume`, `folder`, `format` (csv|parquet), `target` (catalog.schema.table), `max_files` (1..10, default 1).
  Takes up each new file once (the claim is kept per pipeline and step, given back if the import cannot be queued); first file creates the table.
- Step kind **`maintenance`**: `table`, `action`, `older_than` (what `compute::ScheduledMaintenance` takes).
- **`job` step**: compare `compute::JobRequest` with the pipeline job step and carry over what is missing (secrets, connections, arguments),
  with the same permission checks at run time as a scheduled job had.
- Everything runs as the pipeline owner through `/api/v1/airflow/steps`, 404 not 403, audited in one `Uow`. Failure alerts are `notify`.

## 2. Delete schedules (separate commit)
Routes, service, store, the due-schedule loop, `schedule_alerts` and their delivery, `ScheduleRun` task kind, `launched/schedule_id` on runs,
the `schedule` column of `system.compute.runs` (keep `pipeline`), the erase paths for them, the spec, and the tests of them
(`tests/it/schedules.rs`). Keep alerts (`work/alerts`), which are separate, and the system-tables refresh. Move shared cron helpers to where
they are used. `tests/layering.rs` must pass.

## Done means
Tests for the new step kinds on SQLite (and Postgres if `deploy/dev` is up; say if not), `scripts/full-check.sh --quick` apart from the web
stage, the OpenAPI document and docs regenerated, and `notes/cx-remove-schedules.md` listing **every route, field and behaviour removed** so the
lead can update the console and `web/e2e/workflow.spec.mjs`. Do not push.
