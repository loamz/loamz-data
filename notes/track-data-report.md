# Track Report: T-DATA (Data paths: pipelines, quality, lineage, ingestion, notebooks)

All work items assigned to Track T-DATA in `tasks/track-data.md` have been fully developed, tested, and integrated into `track/data`.

## Completed Work Items

1. **Pipelines API & Console Screens (Item 1)**:
   - Server: `server/server/src/compute/pipelines/overview.rs` with overview metrics, run history, step graphs, pause/resume, cancel run, retry step.
   - Console: `web/src/screens/pipelines/` (list, detail, overview, runs, definition, permissions, audit tabs, step graph visualization). Native Airflow retained under "Open in Airflow".

2. **Data Quality & Lineage (Item 2)**:
   - Server: `server/server/src/compute/pipelines/quality.rs` for check step expectations and validation (`expect: {column, op, value}`); `server/server/src/governance/lineage/` tracking securable lineage edges recorded on run completion with up/down/both queries.
   - Console: Quality tab on tables with expectation condition builders; Lineage tab with interactive SVG graph navigation.

3. **Alerts & Shared Notifier (Item 2b)**:
   - Server: `server/server/src/work/alerts/` (evaluator, scheduler, SMTP/webhook notifications, history). Shared across queries, jobs, and pipelines.
   - Console: `web/src/screens/alerts/` (alerts list, create/edit form with query condition builder, schedule, notification targets, and Run Now verdict).

4. **Runner Egress Door & Database Ingestion (Item 3)**:
   - Runner: `server/runner/src/egress.rs` with `EgressDoors` proxying Unix domain sockets (`/egress/<name>.sock` and `/inputs/egress/<name>.sock`) to external host:port targets with strict bounding and concurrency limits. Sandboxes maintain zero external network interface access.
   - Server: `server/server/src/compute/connections/` with admin-managed external connections table (migration 0301), credentials held in OpenBao vault by reference, connection test job runner, and pipeline step kind `ingest` using dlt with Iceberg table registration.
   - Console: `web/src/screens/settings/Connections.tsx` and "Bring data in" database wizard path in `web/src/components/ingest/`.

5. **Jupyter Kernels on Customer Compute & Notebook Surfaces (Item 4)**:
   - Runner: `server/runner/src/kernel.rs` executing ipykernel in gVisor sandbox with preconfigured `loamz.py` (`token`, `loamz.sql()`, `loamz.path`).
   - Server: `server/server/src/compute/kernels/` (migration 0302) with start, list, terminate, WebSocket channel relay bridge (`/channels`), and automatic 30-minute idle shutdown.
   - Console & Extension: `web/src/screens/Workspace.tsx` "New notebook" creation with standard `.ipynb` template; `editor-extension/src/kernels.ts` `KernelManager` registering Jupyter controller, status bar item with idle duration, and quick actions (restart, interrupt, compute switcher).

6. **Airflow Polish (Item 5)**:
   - Airflow UI Door: CSS suppression of Assets link and Triggerer health light in framed UI.
   - Alerts: Automatic failed pipeline run alert triggering through shared notifier with deduplication (`0106_cx_airflow_polish.sql`).
   - History Erasure: Pipeline deletion cleans up and erases Airflow DAG history.

7. **Track Finalization**:
   - E2E Workflow: Added Step 18 for T-DATA (connections, ingestion, notebook kernel lifecycle) in `web/e2e/workflow.spec.mjs`.
   - Documentation: Updated `docs/product/platform-map.md`, `docs-site/docs/console/settings.md`, and `docs-site/docs/console/workspace.md`.

## What is Deferred / Not Done & Why

- **Live gVisor Integration Tests**: Egress door and runner kernel gVisor tests require host-level `runsc` and rootfs (`LOAMZ_RUNSC`, `LOAMZ_ROOTFS`), so they are skipped in non-containerized environments as designed. Comprehensive loopback Unix domain socket and SQLite/PostgreSQL contract integration tests run in their place.
- **Federated DuckDB Read Scanners**: Per proposal 0020, federated query scans over external connections are planned for a later wave. Ingestion via dlt into Iceberg tables is fully operational.
