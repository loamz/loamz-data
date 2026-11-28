# P3, governance and registry for Agents (repo `../loamz-agents`, new worktree `../loamz-agents-p3`, branch task/p3-governance from main)
Read `../loamz-agents/CLAUDE.md`, `docs/product/agents-enterprise-plan.md` (here, section P3), `tasks/README.md` ("build first, test once": write the whole batch, then one focused test run).
Data (`../loamz-data`) is read-only for you. Do NOT touch `features/automation/workflows/` or `kernel/agents/workflow*.py` (the lead has them in `../loamz-agents-w1`) or the console (`../loamz-agents-ui`, Antigravity).

## First (30 min, no code): read what exists
List what the agent registry, audit and erase already do (`grep` the features and stores). Write what is already built in your handoff so nothing is rebuilt: the earlier inventory was wrong more than once.

## Do (commit after each; skip an item that already exists and say so)
1. **Registry fields and versions.** An agent has owner, status (draft, published, retired), risk tier; publishing makes an **immutable version** (like skills): running an agent uses its published version; draft edits never change a running one. History, rollback (publish an old version again), every change audited.
2. **Per-agent limits** enforced by the runtime, not the prompt: max steps, spend budget per run, tool risk cap (a tool above the cap is refused and audited). Defaults per workspace, an agent may only lower them.
3. **Tenant audit API:** `GET /api/v1/audit` queryable (who, what, when, agent, run; paged) and exportable (NDJSON). Workspace admins only; anyone else gets 404, never 403. Every new write in this task writes its audit entry in the same transaction.
4. **Erase covers all data** of a person and of an agent: add every new table of this task to the GDPR eraser, with a test that fails when a table is missed.

## Rules
404 never 403; secrets by reference; stores use `loamz.engine.sql.migrate` with a versioned script (non-destructive); APIs under `/api/v1`, errors RFC 9457; strict typing, no `Any`; no back-compat shims (nothing is deployed). Run `make spec` if routes change.

## Done means
`ruff` clean; one focused run: `env -u VIRTUAL_ENV uv run pytest -n 4 server/agents/tests` (that variable points at the main checkout otherwise); handoff `notes/p3-governance-handoff.md` (changed, decisions, not tested, risks). Short subjects (under 100 characters), no trailers; do not merge or push.
