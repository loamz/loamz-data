# Alerts, data-quality and lineage screens (branch task/ag-alerts-quality-lineage-pages)

Lane: **Antigravity**. Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

## Goal
People create alerts on queries, see data-quality results on tables, and see where a table's data came from and goes to.

## Read first
`docs/proposals/0019-bi-alerts-quality.md` (Alerts, Data quality), `docs/proposals/0020-notebooks-ingestion-lineage.md` (Lineage), `web/src/screens/Queries.tsx`, `web/src/screens/Catalog.tsx`, `web/src/components/TableTab.tsx`.

## You own
`web/src/screens/alerts/`, `web/src/components/alerts/`, `web/src/components/lineage/`, `web/src/components/quality/`, `web/src/mocks/alerts.ts`. Alerts are a tab beside Queries in the SQL area (route `alerts`), and the SQL editor's left pane gets an Alerts list; Quality and Lineage are tabs in `Catalog.tsx` (add the tab triggers and two `TabsContent` blocks; nothing else there).

## Rules for this kind of task
Console only. Use the design system (`web/src/design/`, never edit it; rules in `web/src/design/DESIGN.md`): orange = action, violet = selected, icons one size, calm screens.
Every screen has a loading, empty, error and "you can't see this" (404) state, works in light and dark and at phone width. Names, never ids. Build against the shapes in the proposal with a
small mock layer (`web/src/mocks/<area>.ts`, switched on by `?mock=1`) so you do not wait for the server; switch to the real routes when they answer.
Add your sidebar item, route and api functions near the end of `WorkspaceShell.tsx`, `route.ts`, `api.ts`; add a step to `web/e2e/workflow.spec.mjs` when the server side is live.

## Deliverables (one `- [ ]` each in `notes/ag-alerts-quality-lineage-pages-todo.md`)
1. Alerts list (name, state dot ok/triggered/error, last checked, schedule, owner, notify summary) and create/edit page: pick a saved query or write SQL (the editor component of the SQL screen), a **condition builder** (column, operator, value, or "has rows"/"has no rows"), schedule (reuse the cadence picker of Jobs), notify (webhook reference picker, email addresses), Run now with the result and the verdict shown, History tab (checks with value and state), pause/resume.
2. Quality tab on a table: latest result of every check naming it (pass/fail/warn, value, when, pipeline and step as links), a small trend, empty state explaining checks are pipeline steps.
3. Lineage tab (tables, views, volumes, models, feature views, endpoints): left-to-right graph (use a small dependency-free SVG layout, no heavy library), upstream and downstream with depth 1 to 3 selector, node click opens the object, edge click shows the run or pipeline (name, when, who), hidden nodes are simply absent, empty state.
4. Mock layer for `/alerts`, `/securables/{id}/lineage` and the quality results until their server tasks are integrated.

## Out of scope
Dashboards (wave C), server code.

## Done when
The e2e step creates an alert, runs it, sees the verdict; opens a table's Lineage tab.
- `notes/ag-alerts-quality-lineage-pages-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
