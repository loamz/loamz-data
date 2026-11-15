# Gateway usage, budgets and traces list (branch task/cx-gateway-usage-budgets)

Track: **T-AI** (work item; suggested hands: Codex). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
Per-person and per-endpoint accounting and budgets for gateway calls, from the traces MLflow already writes.

## Read first
`docs/proposals/0015-ai-gateway.md` (Contract: usage, budgets, traces; Spike result: budgets findings), `server/server/src/ai/mlflow/traces.rs` (how traces are read and filtered by person), `scripts/gateway_spike.py` (trace search call).

## You own
`server/server/src/ai/gateway/{model,store,service,usage,budgets,api}.rs` (new module `ai/gateway/`; the lead adds the door files `door.rs` and `endpoints.rs` in the same folder later: you never touch those). Migration 0102.

## Rules for this kind of task
Server only (Rust, `server/server/src/<area>/<feature>/` as `model.rs` pure, `service.rs`, `store.rs`, `api.rs`), plus the one `.merge` line in `lib.rs`, a migration file `server/server/migrations/<number>_<task>.sql`
(SQLite and PostgreSQL portable subset, see CLAUDE.md), paths appended to `specs/data/v1/openapi.yaml` (the spec test must agree), and focused tests in `server/server/tests/it/<feature>.rs` on SQLite and PostgreSQL
(`both!` macro as in `tests/it/pipelines.rs`). Rules: every change and its audit entry are one `Uow`; a caller who may not see a thing gets 404; rights are checked with `iam::require` / `iam::may` as the person now;
errors are problem+json; no secrets in logs. Do not edit `ai/mlflow/`, `compute/pipelines/door.rs`, `governance/workspaces/ui_session.rs`, `server/runner/`.

## Deliverables (one `- [ ]` each in `notes/cx-gateway-usage-budgets-todo.md`)
1. Trace source trait `TraceSource` (search gateway traces of a workspace by endpoint, person and time) with a real implementation calling MLflow's `api/3.0/mlflow/traces/search` through `ai::mlflow::service::send` as the service (read it, do not edit it) and a fake for tests; a trace's person and cost attributes (`mlflow.trace.cost`, token usage) are in the spans: read them as `traces.rs` does.
2. A rollup job (`work_forever` task in the module, every minute) writing `gateway_usage(workspace, person, endpoint, day, requests, input_tokens, output_tokens, cost_usd)` and remembering the last trace time per workspace so a trace is counted once.
3. Routes `GET /usage`, `GET /traces` of the contract (admin: everyone, member: own only).
4. Budgets: `gateway_budgets` table, routes `GET/PUT/DELETE /budgets`; a `check(app, ws, person, endpoint) -> Result<(), BudgetExceeded>` function the door calls before forwarding (person and endpoint scopes enforced by you from `gateway_usage` plus an in-memory running total; workspace scope also exposes the value to write to MLflow, the lead wires that); exceeded → alert row through the shared notifier when it exists, else a `tracing::warn`.
5. Tests with the fake trace source.

## Out of scope
Doors, MLflow edits, the console.

## Done when
Usage by person adds up to the total; a person sees only their own; a budget refuses at the amount.
- `notes/cx-gateway-usage-budgets-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
