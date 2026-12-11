# 0020: Notebooks, ingestion with egress, lineage

Status: proposed 15 Nov 2026. Owner: the lead (kernel relay, egress door), Codex (connectors, lineage), Antigravity (pages and extension surfaces). Lineage is Wave A; ingestion and notebooks Wave C.
Update, 6 Dec 2026: DuckDB replaced by Polars.

## Lineage (Wave A, Codex)

Edges are recorded from what already passes through the server: every statement is parsed (`compute/sql.rs` lists the tables it reads), jobs declare `reads` and `table_writes`, imports name source file and target, pipelines name their steps' objects, feature views name their source, serving names its model.
- **Table** `lineage_edges(id, workspace_id, src_kind, src_id, dst_kind, dst_id, via_kind, via_id, run_id, at_ms)` (ids are securable ids; `via` is the run or pipeline that made the link); recorded on run completion in one transaction with the run's final state; de-duplicated per `(src, dst, via)` with a count and last time.
- **Route:** `GET /api/v1/workspaces/{ws}/securables/{id}/lineage?direction=up|down|both&depth=2` → `{nodes:[{id, kind, name, path}], edges:[{src, dst, via:{kind, id, name}, last_ms, count}]}`. **A node the caller may not BROWSE is left out with its edges** (404 semantics); the depth is capped at 5 and 200 nodes.
- **Console (Antigravity):** a **Lineage** tab on tables, views, volumes, models, feature views and endpoints: a left-to-right graph, click a node to open it, click an edge to open the run or pipeline that made it.
- Column-level lineage and OpenLineage export are later.

## Ingestion with egress (Wave C)

People need data from SaaS and databases. **Tool:** dlt (Apache-2.0; verified sources and its destination writes), run as a step in a sandbox. The sandbox has **no network**, so this needs the **egress door** (lead): like the catalog and storage doors in `server/runner/src/door.rs`, a third Unix socket that forwards only to **hosts named by the connection**, with the connection's secret injected by the server, never visible to the script.
- **Object:** `connections` table (workspace-level, admin-managed): `{name, kind:"postgres|mysql|http|s3|sheets", host, port, database, secret:"loamz-data/conn#name", allowed_hosts:[...]}`; routes `GET/POST/PUT/DELETE /api/v1/workspaces/{ws}/connections`, `POST /connections/{name}/test`.
- **Step kind `ingest`** (pipelines) and a one-off `POST /api/v1/workspaces/{ws}/ingest`: `{connection:"name", source:{tables:["orders"]|query|endpoint}, target:"catalog.schema.table", mode:"replace|append|merge", key:"id"}` → a run that reads through the egress door and writes the Iceberg table with `table_writes`.
- **Federated read** (later): DuckDB scanners (postgres, mysql) through the same door, so `SELECT ... FROM pg.orders` works as a statement.
- **Console:** Settings gets **Connections**; a Jobs "Bring data in" wizard gets a "From a database or app" path.

## Notebooks (Wave C)

Jupyter kernels on customer compute, inside the editor. The editor (OpenVSCode with the Jupyter extension) talks to a **kernel gateway URL** on our door; kernels run as a `kernel` run kind on the runner with the same **relay** as serving (0017): the browser's websocket frames are carried over the runner's outbound connection.
- Routes: `POST /api/v1/workspaces/{ws}/kernels` (start, with compute and environment) → `{id, state}`, `GET /kernels`, `DELETE /kernels/{id}`, `GET /kernels/{id}/channels` (websocket, the person's editor token), idle stop after 30 minutes.
- In the kernel: `import loamz` is set up (the person's token, `loamz.sql`, `loamz.path`), no secrets from the host. Environments (`uv`) per workspace are a separate small task.
- **Console / extension (Antigravity):** Workspace gets "New notebook"; the extension's status shows the kernel (compute, idle).

## Not here

CDC and streaming ingestion, a visual ETL designer, notebook scheduling beyond "run this notebook as a job" (a job runs `jupyter nbconvert --execute` in the sandbox, later).
