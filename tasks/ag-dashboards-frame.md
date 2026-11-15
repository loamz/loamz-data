# Dashboards frame page (branch task/ag-dashboards-frame)

Track: **T-BI**. Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
The console frames Superset as Dashboards.

## Read first
`docs/proposals/0019-bi-alerts-quality.md` (Dashboards), `web/src/screens/AirflowView.tsx` (the frame pattern), `web/src/site.ts`.

## You own
`web/src/screens/DashboardsView.tsx`; add `supersetOrigin` to `site.ts`, the `/superset` proxy line to `vite.config.ts`, `superset` to the sign-out loop in `auth.ts`. Sidebar gets **Dashboards** (SQL group).

## Rules for this kind of task
Console only. Use the design system (`web/src/design/`, never edit it; rules in `web/src/design/DESIGN.md`): orange = action, violet = selected, icons one size, calm screens.
Every screen has a loading, empty, error and "you can't see this" (404) state, works in light and dark and at phone width. Names, never ids. Build against the shapes in the proposal with a
small mock layer (`web/src/mocks/<area>.ts`, switched on by `?mock=1`) so you do not wait for the server; switch to the real routes when they answer.
Add your sidebar item, route and api functions near the end of `WorkspaceShell.tsx`, `route.ts`, `api.ts`; add a step to `web/e2e/workflow.spec.mjs` when the server side is live.

## Deliverables (one `- [ ]` each in `notes/ag-dashboards-frame-todo.md`)
1. Frame page copied from `AirflowView.tsx`: ticket to `s-<id>`, theme and address through the bridge, renewal, error state when Superset is not set up.

## Out of scope
Superset itself and its door (the track owner builds those, see `track-bi.md`).

## Done when
Works against a dev Superset and says plainly when it is absent.
- `notes/ag-dashboards-frame-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
