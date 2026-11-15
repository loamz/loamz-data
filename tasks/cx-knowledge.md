# Knowledge base module (branch task/cx-knowledge)

Track: **T-KNOW** (work item; suggested hands: Codex). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
Knowledge bases: sources, indexing jobs that write ordinary tables, strategies (hybrid, tree, graph), and a grant-filtered search.

## Read first
`docs/proposals/0018-knowledge-bases.md` (all of it), `compute/import_job.py` (server-written job), `compute/functions/`, `../loamz-agents/server/agents/src/loamz/server/agents/features/knowledge/` and `server/runtime/src/loamz/runtime/` (the retrieval library the job uses: read its public interface only), DuckDB `fts` and `vss` extensions.

## You own
`server/server/src/compute/knowledge/` (new, with the job script `index_job.py`) and the `knowledge_base` kind in `catalogs/model.rs` and `kernel/authz.rs`. Migration 0203.

## Rules for this kind of task
Server only (Rust, `server/server/src/<area>/<feature>/` as `model.rs` pure, `service.rs`, `store.rs`, `api.rs`), plus the one `.merge` line in `lib.rs`, a migration file `server/server/migrations/<number>_<task>.sql`
(SQLite and PostgreSQL portable subset, see CLAUDE.md), paths appended to `specs/data/v1/openapi.yaml` (the spec test must agree), and focused tests in `server/server/tests/it/<feature>.rs` on SQLite and PostgreSQL
(`both!` macro as in `tests/it/pipelines.rs`). Rules: every change and its audit entry are one `Uow`; a caller who may not see a thing gets 404; rights are checked with `iam::require` / `iam::may` as the person now;
errors are problem+json; no secrets in logs. Do not edit `ai/mlflow/`, `compute/pipelines/door.rs`, `governance/workspaces/ui_session.rs`, `server/runner/`.

## Deliverables (one `- [ ]` each in `notes/cx-knowledge-todo.md`)
1. Kind, definition table, validation, `POST /index` creating a job as the person with `reads` for every source volume and `table_writes` for `<kb>_index.*`; the job script chunks, embeds (gateway endpoint via the Data API), builds outline and graph tables incrementally (state in `kb_state`).
2. `POST /search` for strategies hybrid, tree, graph and auto, running the retrieval SQL as the caller (compute statements) and **filtering results by the caller's current rights on each result's source**; trace to MLflow through the existing service call.
3. `GET /outline` and `GET /section` for tree walking.
4. Tests with a fake embedding endpoint (deterministic vectors) and two people with different volume rights.

## Out of scope
The Agents repo's code (use it as an installed package in the job only), the console.

## Done when
A person who cannot read a source volume never sees chunks from it; tree and hybrid answers differ as designed.
- `notes/cx-knowledge-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
