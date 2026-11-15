# Pipelines overview API (branch task/cx-pipelines-api)

Track: **T-DATA** (work item; suggested hands: Codex). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
The routes our own pipelines pages need: list, runs with steps, trigger, cancel, retry a step, pause and resume.

## Read first
`docs/proposals/0014-airflow-in-the-console.md` (Addendum is the contract), `server/server/src/compute/pipelines/{service,door,store}.rs`, `deploy/airflow/`, Airflow's REST API (`/airflow-ui/api/v2`, spike in `scripts/airflow_spike.py` shows the calls and their shapes).

## You own
`server/server/src/compute/pipelines/overview.rs` (new) and its tests; you may make `token_for` in `door.rs` `pub(crate)` (one-word change, the lead resolves any conflict). Migration range 0101.

## Rules for this kind of task
Server only (Rust, `server/server/src/<area>/<feature>/` as `model.rs` pure, `service.rs`, `store.rs`, `api.rs`), plus the one `.merge` line in `lib.rs`, a migration file `server/server/migrations/<number>_<task>.sql`
(SQLite and PostgreSQL portable subset, see CLAUDE.md), paths appended to `specs/data/v1/openapi.yaml` (the spec test must agree), and focused tests in `server/server/tests/it/<feature>.rs` on SQLite and PostgreSQL
(`both!` macro as in `tests/it/pipelines.rs`). Rules: every change and its audit entry are one `Uow`; a caller who may not see a thing gets 404; rights are checked with `iam::require` / `iam::may` as the person now;
errors are problem+json; no secrets in logs. Do not edit `ai/mlflow/`, `compute/pipelines/door.rs`, `governance/workspaces/ui_session.rs`, `server/runner/`.

## Deliverables (one `- [ ]` each in `notes/cx-pipelines-api-todo.md`)
1. Overview service: calls Airflow at `app.airflow_url` with the caller's token (`door::token_for`), maps Airflow's Dag, Dag run and task instance JSON to the shapes of the addendum, joins `pipeline_step_runs` to put `loamz_run_id` on each step, and restricts every answer to what `service::access` lets the caller see.
2. Routes: list, runs, trigger (409 when paused), cancel, retry step (clear the task instance and downstream), pause, resume; EXECUTE for writes, SELECT for reads; each audited (`pipeline.run`, `pipeline.cancel`, `pipeline.pause`...).
3. Triggering as the API (for Agents): `POST .../runs` works with an agent's token pair (the person's rights AND the agent's) like other routes.
4. Tests with a small fake Airflow (an axum server in the test, serving the JSON of the few endpoints used) so they run without the real Airflow; one ignored test that uses the real one if `~/.cache/loamz/airflow-venv` exists.

## Out of scope
The framed UI, `door.rs` beyond one visibility change, the operator.

## Done when
A person with SELECT but not EXECUTE can read and not trigger; a person with neither gets 404; paused returns 409.
- `notes/cx-pipelines-api-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
