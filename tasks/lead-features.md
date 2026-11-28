# The feature store: Feast, as catalog objects (branch task/lead-features)

Read `tasks/README.md`, `AGENTS.md`, `docs/proposals/0017-serving-and-features.md` (Feature store), `tasks/cx-features.md` (an older brief for the same work: the
rules and file layout still hold; ignore its "server only" limits, you do server, job and console), `compute/import_job.py`, `compute/maintenance_job.py`,
`compute/connections/` (governed connections and the egress door, on main), `compute/serving/`, and Feast's documentation (pin a version and record it
in the proposal). Worktree `../loamz-data-lead-features`. Test rule: 2 minutes; heavy commands only through `scripts/heavy.sh` (never wrap scripts
that take it themselves).

## Why
Serving, ingestion and the sandbox image exist now; the feature store is the missing piece of the ML platform (Databricks: Feature Store). Feast
(Apache-2.0) is the standard open-source tool. We write the seam (catalog object, grants, audit, sandboxed jobs); Feast does the joins.

## Decisions (change only with a reason, written in the handoff)
- Catalog kind `feature_view` (`catalog.schema.name`) with privileges SELECT (read features), MODIFY (change, materialize), MANAGE, as other kinds.
  The definition is **data** (a table `feature_defs`, checked on write): entities (name, join key, type), source table, event timestamp column,
  features (name, type, description), ttl, online on/off. A person's Python or `feature_store.yaml` is never run on the host: the job script, written by
  the server, builds Feast's objects in the sandbox from the definition JSON.
- **Offline:** `POST /features/historical` runs Feast's point-in-time join over the Iceberg sources as a job as the person (`reads` on the sources,
  `table_writes` for the output table), exactly like an import. SELECT on every source and on every view is checked at submit and at lease.
- **Online store:** a PostgreSQL table in a database the customer owns, reached through a **governed connection** (the egress door, TLS, `USE_CONNECTION`):
  the materialize job writes it from the sandbox, and the server reads it for `POST /features/online` using the same connection's secret by
  reference from OpenBao (the server's own outbound connection, like its Postgres; TLS required, plain only to loopback). The definition names the
  connection. No connection: `online` routes answer 503 with a plain message. Keys and values only; no other table of that database is ever touched
  (a schema the server creates, `loamz_features`, and nothing else).
- Lineage: materialize records source table → view; serving a model that names a view records view → endpoint (`governance/lineage`).
- p95 of `/features/online` under 50 ms for 100 keys is a goal to measure and write down, not a promise to fake.

## Do
1. Server: kind, privileges (authz, iam, catalogs create path, spec, erase and drop durable tasks), definition validation, routes under
   `/api/v1/workspaces/{ws}/features…`, the two job scripts, lineage, audit, tests on SQLite and Postgres (`both!`) with a tiny source table and a real
   Postgres as the online store (the dev one on 127.0.0.1:55434). If Feast is not in the sandbox image, add it to `server/runner/rootfs/Dockerfile`
   (pinned) and say how to rebuild; do not overwrite `~/.cache/loamz/rootfs` while others use it: build to `~/.cache/loamz/rootfs-features` and test with it.
2. Proof: `scripts/features-smoke.py` on your own server and runner in gVisor: a source table, create the view, materialize, read online values, run a
   point-in-time join and check that no future value leaks into a row (the test that matters most), bob without SELECT gets 404 on everything.
3. Console (`web/src/screens/features/`, today a stub): list, create dialog (source table picker, entity and feature rows, timestamp, ttl, online +
   connection), detail (Schema, Source, Materialization history from runs, a Preview that calls the online route, Access), design system only.
4. Docs: docs-site page, spec regenerated (`gen_api.py`), proposal 0017 amended.

## Done means
Focused tests, layering, clippy, `pnpm exec tsc --noEmit`, `pnpm test`, the smoke output in `notes/lead-features-handoff.md` with what you could not run.
Commit in small steps, short subjects, no trailers; do not push or merge; do not touch the dev stack on 8020/5180/8097/5100/8095.
