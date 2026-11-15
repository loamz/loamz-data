# Serving module (server side) (branch task/cx-serving)

Track: **T-SERVE** (work item; suggested hands: Codex). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
Endpoints as catalog objects with a state machine, a request relay queue and the routes of the proposal. The runner side is the lead's; you build the server half to a written protocol.

## Read first
`docs/proposals/0017-serving-and-features.md` (Serving), `server/server/src/compute/functions/` (a catalog kind with a definition table: copy its shape), `compute/service.rs` (`lease`, `heartbeat`, `complete`, the agent protocol), `compute/api.rs` agent routes.

## You own
`server/server/src/compute/serving/` (new) and the `endpoint` kind in `governance/catalogs/{model.rs}` plus `kernel/authz.rs` (`CreateEndpoint`; copy what `Pipeline` needed: grep `Pipeline`). Migration 0201.

## Rules for this kind of task
Server only (Rust, `server/server/src/<area>/<feature>/` as `model.rs` pure, `service.rs`, `store.rs`, `api.rs`), plus the one `.merge` line in `lib.rs`, a migration file `server/server/migrations/<number>_<task>.sql`
(SQLite and PostgreSQL portable subset, see CLAUDE.md), paths appended to `specs/data/v1/openapi.yaml` (the spec test must agree), and focused tests in `server/server/tests/it/<feature>.rs` on SQLite and PostgreSQL
(`both!` macro as in `tests/it/pipelines.rs`). Rules: every change and its audit entry are one `Uow`; a caller who may not see a thing gets 404; rights are checked with `iam::require` / `iam::may` as the person now;
errors are problem+json; no secrets in logs. Do not edit `ai/mlflow/`, `compute/pipelines/door.rs`, `governance/workspaces/ui_session.rs`, `server/runner/`.

## Deliverables (one `- [ ]` each in `notes/cx-serving-todo.md`)
1. Kind `endpoint` and its definition table, create/update/delete through the securables routes (like pipelines), validation of the definition.
2. State machine: stopped, starting, ready, failed, with `start`/`stop`, a `serve` run created on start (reuse `submit_job` machinery with a new run kind and no timeout) and cancelled on stop or idle.
3. Relay: tables `serve_requests`, routes `POST /api/v1/agent/serve/{run}/next` (long poll, agent-authenticated like `lease`) and `/respond/{id}`, request timeouts, body limit 4 MiB, per-endpoint concurrency cap; `POST /serving/{id}/invocations` enqueues, wakes a stopped endpoint, waits up to 60 s, returns the model server's answer or 503/504.
4. Stats for the status route and `serving_calls` rows (no payloads), logs tail from the run's stdout.
5. Tests with a fake agent loop (a test task that plays the runner: leases the serve run, answers requests).

## Out of scope
The runner (lead), the console.

## Done when
A fake runner can serve a request end to end; stop cancels the run; a person without EXECUTE gets 404.
- `notes/cx-serving-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
