# Dashboards frame, Connections and notebook surfaces (branch task/ag-dashboards-connections-notebooks)

Lane: **Antigravity**. Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

## Goal
The console frames Superset (Dashboards), lets admins manage connections to outside databases and apps, and lets people start a notebook kernel from Workspace.

## Read first
`docs/proposals/0019-bi-alerts-quality.md` (Dashboards), `docs/proposals/0020-notebooks-ingestion-lineage.md` (Ingestion, Notebooks), `web/src/screens/AirflowView.tsx` (the frame pattern), `web/src/screens/Settings.tsx`, `editor-extension/`.

## You own
`web/src/screens/DashboardsView.tsx`, `web/src/screens/settings/Connections.tsx`, `web/src/components/ingest/`, `web/src/mocks/connections.ts`, and `editor-extension/src/kernels.ts` for the editor status. Sidebar gets **Dashboards** (SQL group); Settings gets a **Connections** tab; Jobs' Bring-data-in wizard gets a "From a database or app" path.

## Rules for this kind of task
Console only. Use the design system (`web/src/design/`, never edit it; rules in `web/src/design/DESIGN.md`): orange = action, violet = selected, icons one size, calm screens.
Every screen has a loading, empty, error and "you can't see this" (404) state, works in light and dark and at phone width. Names, never ids. Build against the shapes in the proposal with a
small mock layer (`web/src/mocks/<area>.ts`, switched on by `?mock=1`) so you do not wait for the server; switch to the real routes when they answer.
Add your sidebar item, route and api functions near the end of `WorkspaceShell.tsx`, `route.ts`, `api.ts`; add a step to `web/e2e/workflow.spec.mjs` when the server side is live.

## Deliverables (one `- [ ]` each in `notes/ag-dashboards-connections-notebooks-todo.md`)
1. Dashboards frame page copied from `AirflowView.tsx` with origin `s-<id>` (add `supersetOrigin` to `site.ts`, the vite proxy line for `/superset`, the sign-out DELETE for `superset`).
2. Connections (admin only): table (name, kind, host, last tested, used by), create dialog by kind with a secret that is write-only, **Test** button showing the result, delete with a warning of what uses it.
3. Bring-data-in path: choose a connection, tables or a query (with a preview of 20 rows from the test route), target `catalog.schema.table`, mode and key, Run; shows the run.
4. Workspace: a "New notebook" action that starts a kernel (`POST /kernels`) and opens the notebook in the editor; the extension's status bar shows kernel name and idle time.

## Out of scope
Superset itself, the egress door, kernels on the runner.

## Done when
Frames and pages work against mocks and degrade cleanly when the server pieces are missing.
- `notes/ag-dashboards-connections-notebooks-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
