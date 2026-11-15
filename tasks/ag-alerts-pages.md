# Alerts screens (branch task/ag-alerts-pages)

Track: **T-DATA**. Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
People create alerts on queries and see their state and history.

## Read first
`docs/proposals/0019-bi-alerts-quality.md` (Alerts), `web/src/screens/Queries.tsx`, the cadence picker in `web/src/components/NewJob.tsx`.

## You own
`web/src/screens/alerts/`, `web/src/components/alerts/`, `web/src/mocks/alerts.ts`. Alerts are a tab beside Queries in the SQL area (route `alerts`) and an Alerts list in the SQL editor's left pane.

## Rules for this kind of task
Console only. Use the design system (`web/src/design/`, never edit it; rules in `web/src/design/DESIGN.md`): orange = action, violet = selected, icons one size, calm screens.
Every screen has a loading, empty, error and "you can't see this" (404) state, works in light and dark and at phone width. Names, never ids. Build against the shapes in the proposal with a
small mock layer (`web/src/mocks/<area>.ts`, switched on by `?mock=1`) so you do not wait for the server; switch to the real routes when they answer.
Add your sidebar item, route and api functions near the end of `WorkspaceShell.tsx`, `route.ts`, `api.ts`; add a step to `web/e2e/workflow.spec.mjs` when the server side is live.

## Deliverables (one `- [ ]` each in `notes/ag-alerts-pages-todo.md`)
1. List (name, state dot ok/triggered/error, last checked, schedule, owner, notify summary) and a create/edit page: pick a saved query or write SQL (the editor component of the SQL screen), a condition builder (column, operator, value, or has rows / has no rows), schedule (reuse the cadence picker), notify (webhook reference picker, email addresses), Run now with the result and verdict, History tab, pause and resume.
2. Mock layer for `/alerts` until `cx-alerts-notify` is integrated.

## Out of scope
Quality and lineage tabs (T-DATA), server code.

## Done when
The e2e step creates an alert, runs it, sees the verdict.
- `notes/ag-alerts-pages-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
