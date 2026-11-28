# Agents' tools and skills from MLflow, governed (branch task/ag-agents-registries)

Read `tasks/README.md`, `AGENTS.md` (no stand-ins), `CLAUDE.md`, `docs/proposals/0013*`, `docs/design/mlflow-contract.md`. Phase 2 of the owner's plan:
Loamz Agents is the only agent runtime; **only MLflow's safe features** (nothing that runs on MLflow's server). Worktree
`../loamz-data-ag-agents-registries`. This repo only. Codex is working in `../loamz-agents-gateway-mcp` and the Features branch: stay out of both.
Heavy commands through `scripts/heavy.sh`; tests under 2 minutes; do not touch the dev stack (8020/5180/8097/5100/8095/8000): start your own.

## Why
MLflow 3.18 has an **MCP server registry** and a **skills registry** (`mlflow/server/mcp_server_api.py`, `skill_registry_api.py` in
`~/.cache/loamz/mlflow-venv`), with permission types `mcp_server` and `skill`. The framed page shows "MCP" and "Skills" tabs that do not work, because
our gateway serves neither. Do not build our own registry: put grants and audit in front of MLflow's.

## The pattern to copy
Prompts. A catalog object `catalog.schema.name`, Data decides who may do what (`iam`), MLflow's own roles are synced from it (native mode), and only
listed routes are forwarded: `server/server/src/ai/mlflow/{model.rs (route allowlist), registry.rs (prompts), native.rs (role sync), door.rs, ui.rs}`.
Deny by default: a route not listed is 404.

## Do (commit after each)
1. **Skills:** catalog kind `skill` with CREATE_SKILL on the schema, SELECT, MODIFY, MANAGE; create, version, alias, tags, search, get, delete through the
   gateway for the `mlflow` client (`mlflow.genai.skills`) and the framed page. Search returns only what the person may see. Drop and erase are the
   durable tasks other kinds use.
2. **MCP servers:** the same for kind `mcp_server` (`mlflow.genai.mcp_servers`: server, versions, aliases, tags, access endpoints, search).
   **No server-side fetching:** anything that makes MLflow or Data fetch a URL (register-from-url, tool discovery or refresh) is refused; the client
   may read the file itself and send its content. Never store a credential in the registry: refuse a body carrying headers, tokens or passwords.
3. **The Data MCP server** (`/api/v1/workspaces/{ws}/mcp`) appears in each workspace's registry without anyone registering it.
4. **Page:** unhide the two tabs (`NOT_YET` in `door.rs`) once they work; the Agents page's Tools tab links to them.
5. **Proof:** focused tests on SQLite and Postgres for every route (allowed, and 404 for a person without the right; a job token and a delegated agent
   narrowed as elsewhere), `tests/it/isolation.rs` still green, layering green, and `scripts/mlflow-registries-smoke.py` against your own server and a
   real MLflow with the standard client: register a skill and an MCP server as ana, pull the skill; bob sees neither until granted.

## Security notes
A skill is instructions to a model: who may write one can steer every agent that uses it. So writing needs CREATE or MODIFY, every change is audited,
and a version once written is never changed. The lead reviews the route list and the role sync line by line before it merges.

## Done means
`scripts/full-check.sh --quick` passes after `git merge main`; smoke output and what you could not check in `notes/ag-agents-registries-handoff.md`.
Short commit subjects, no trailers; do not merge or push.
