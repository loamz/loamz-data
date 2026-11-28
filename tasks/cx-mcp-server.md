# Data MCP server (branch task/cx-mcp-server)

Track: **T-AI** (work item; suggested hands: Codex). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
A governed MCP server at `/api/v1/workspaces/{ws}/mcp` so any MCP client gets the caller's functions, SQL and knowledge search as tools.

## Read first
`docs/proposals/0016-agents-and-triggers.md` (seam 1), `compute/functions/{api,service}.rs`, the MCP specification (streamable HTTP, JSON-RPC `initialize`, `tools/list`, `tools/call`), `ai/mlflow/` is the lead's: do not read it for code.

## You own
`server/server/src/ai/mcp/` (new). No migration.

## Rules for this kind of task
Server only (Rust, `server/server/src/<area>/<feature>/` as `model.rs` pure, `service.rs`, `store.rs`, `api.rs`), plus the one `.merge` line in `lib.rs`, a migration file `server/server/migrations/<number>_<task>.sql`
(SQLite and PostgreSQL portable subset, see CLAUDE.md), paths appended to `specs/data/v1/openapi.yaml` (the spec test must agree), and focused tests in `server/server/tests/it/<feature>.rs` on SQLite and PostgreSQL
(`both!` macro as in `tests/it/pipelines.rs`). Rules: every change and its audit entry are one `Uow`; a caller who may not see a thing gets 404; rights are checked with `iam::require` / `iam::may` as the person now;
errors are problem+json; no secrets in logs. Do not edit `ai/mlflow/`, `compute/pipelines/door.rs`, `governance/workspaces/ui_session.rs`, `server/runner/`.

## Decisions (2026-11-28)
- Use the official Rust MCP SDK (`rmcp`, streamable HTTP server) mounted in our axum router; hand-write the protocol only if it cannot be made to fit,
  and say why in the hand-off. We write the seam (sign-in, rights, audit), not the protocol.
- The route is a workspace place: roles decide who reaches it (`governance/workspaces/model.rs`, `Role::allows`). Viewers and analysts do not; add
  nothing to their lists.
- No stand-ins: every tool calls the real service (`compute::submit_sql`, functions, `compute/knowledge`, pipelines' run). Follow the 2-minute test
  rule in `CLAUDE.md`.

## Deliverables (one `- [ ]` each in `notes/cx-mcp-server-todo.md`)
1. JSON-RPC over streamable HTTP (POST, `Mcp-Session-Id`, SSE not required), authenticated by the caller's Loamz token (a person, or an agent pair).
2. Tools: one per function the caller may EXECUTE (`input_schema` from the function), `sql_query` (one statement through `submit_sql`, rows capped at 200), `list_catalog` (names the caller may BROWSE), `knowledge_search` (`compute/knowledge`), `run_pipeline` (EXECUTE).
3. Every call audited and traced; arguments size limits; tool results are plain text and JSON.
4. Tests with a minimal in-test MCP client.

## Out of scope
Hosting MCP servers of others (Agents' connectors), the console.

## Done when
`tools/list` shows only what the caller may do; `tools/call` for a function runs it as the caller.
- `notes/cx-mcp-server-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
