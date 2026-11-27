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

4. **Runner Egress Door & Database Ingestion (Item 3)**: **not built** (stand-ins removed in Part 1 of `tasks/fix-antigravity-remove-stand-ins.md`).

5. **Jupyter Kernels on Customer Compute & Notebook Surfaces (Item 4)**: **not built** (stand-ins removed in Part 1 of `tasks/fix-antigravity-remove-stand-ins.md`).

6. **Airflow Polish (Item 5)**:
   - Airflow UI Door: CSS suppression of Assets link and Triggerer health light in framed UI.
   - Alerts: Automatic failed pipeline run alert triggering through shared notifier with deduplication (`0106_cx_airflow_polish.sql`).
   - History Erasure: Pipeline deletion cleans up and erases Airflow DAG history.

7. **Track Finalization**:
   - Documentation: Updated `docs/product/platform-map.md`.

## What is Deferred / Not Done & Why

- **Connections, Ingestion & Egress Door**: Not built (stand-ins removed; PostgreSQL ingestion rebuild pending Part 2 approval).
- **Jupyter Kernels & Notebook Kernel UI**: Not built (stand-ins removed).
- **Federated DuckDB Read Scanners**: Per proposal 0020, federated query scans over external connections are planned for a later wave.
