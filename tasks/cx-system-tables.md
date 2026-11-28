# System tables: activity, usage and cost as governed tables (branch task/cx-system-tables)

Read `tasks/README.md`, `AGENTS.md` and `docs/product/stability-plan.md` (lane B, item 1) first. Server only (`server/server/`, specs, tests, docs).
Follow the 2-minute test rule in `CLAUDE.md`. Worktree `../loamz-data-cx-system-tables`.

## Why
Databricks has `system.*` tables, so usage and cost dashboards are ordinary BI over ordinary tables. We have the facts already (`runs`,
`gateway_calls`, `serving_calls`, `lineage_edges`, the audit log) but only behind our own routes. If they are governed tables in a `system` catalog,
Superset (now the BI tool) gives admins dashboards with no code of ours, and SQL, the SDK and agents can read them with the same grants.

## Design (decided; change it only if you find a reason, and say why in the handoff)
- Each workspace has a catalog **`system`**, made with the workspace, owned by the workspace (not a person), read-only to everyone (no one has
  CREATE, MODIFY or WRITE; the server alone writes it). Workspace admins get SELECT on it by default; others get nothing unless an admin grants it.
  It cannot be dropped, renamed or have objects made in it by people. A catalog is one workspace's (`securables.workspace_id`).
- Tables are **Iceberg** like all tables (no other kind exists), written by the server's own **durable export task** (lease, retry, audit like
  other tasks; a watermark per table so a restart neither loses nor repeats rows): it appends new rows as Parquet data files and commits one
  snapshot through the existing tables service, in the same transaction as moving its watermark. Every few minutes; a table is at most that late.
  Say the lateness in the docs.
- First tables, schemas `compute`, `ai`, `access`:
  - `system.compute.runs` (id, kind, state, submitted_by, target, started, finished, queued_ms, run_ms, schedule, pipeline; no SQL text, no output).
  - `system.ai.gateway_calls` (endpoint, person, at, tokens in and out, cost estimate, status), `system.ai.serving_calls` (endpoint, person, at,
    latency, status, bytes; no payloads, as the source has none).
  - `system.access.lineage` (the edges, source and target as names).
  - `system.access.audit` (at, actor, action, target, outcome; no hashes): the audit chain is per **organization** and has no workspace column, so
    include only entries whose target belongs to the workspace, and say exactly how you decide that in the handoff. If it cannot be decided honestly
    for an action, leave that action out; never widen.
- A person erased (`governance/lifecycle`) is erased from these tables too: rewrite or drop the affected files as part of the erase task, verified.
- Reads go through the normal path: parsed statement, `catalog.schema.table` authorized as the person, the sandbox's own lock. No special case.

## Do (commit after each)
1. The `system` catalog, its protections, and the export task with watermarks; `compute.runs` end to end first.
2. The other three tables (and the audit decision).
3. Erase handling and its test (the erased person's rows are gone from the files).
4. A dashboard for admins made through the Superset API in `scripts/dev-dashboards.py` (runs per day by state, gateway cost by endpoint, calls by person):
   proof that BI over system tables works. Superset runs on the dev stack at 8097 behind the door; do not stop the dev stack, make your own server.
5. Docs: a docs-site page `system-tables.md` (tables, columns, lateness, who may read), the OpenAPI/docs regenerated (`docs-site/gen_api.py`).

## Done means
Focused tests on SQLite and Postgres (the export is a task: drive it with the test's own clock, never a sleep), `tests/layering.rs`, and the spec test
pass. A person with no grant gets 404 on `system`; a workspace admin can `SELECT count(*) FROM system.compute.runs` through the SQL route and the
number matches the runs route. Put the audit-scope decision, the lateness, and anything you could not check in `notes/cx-system-tables-handoff.md`.
Commit on your branch; do not merge.
