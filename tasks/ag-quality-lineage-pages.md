# Data-quality and lineage tabs (branch task/ag-quality-lineage-pages)

Track: **T-DATA**. Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
People see data-quality results on a table and where a table's data came from and goes to.

## Read first
`docs/proposals/0019-bi-alerts-quality.md` (Data quality), `docs/proposals/0020-notebooks-ingestion-lineage.md` (Lineage), `web/src/screens/Catalog.tsx`, `web/src/components/TableTab.tsx`.

## You own
`web/src/components/lineage/`, `web/src/components/quality/`, `web/src/mocks/lineage.ts`. Two tabs in `Catalog.tsx` (the tab triggers and two `TabsContent` blocks; nothing else there).

## Rules for this kind of task
Console only. Use the design system (`web/src/design/`, never edit it; rules in `web/src/design/DESIGN.md`): orange = action, violet = selected, icons one size, calm screens.
Every screen has a loading, empty, error and "you can't see this" (404) state, works in light and dark and at phone width. Names, never ids. Build against the shapes in the proposal with a
small mock layer (`web/src/mocks/<area>.ts`, switched on by `?mock=1`) so you do not wait for the server; switch to the real routes when they answer.
Add your sidebar item, route and api functions near the end of `WorkspaceShell.tsx`, `route.ts`, `api.ts`; add a step to `web/e2e/workflow.spec.mjs` when the server side is live.

## Deliverables (one `- [ ]` each in `notes/ag-quality-lineage-pages-todo.md`)
1. Quality tab on a table: latest result of every check naming it (pass, fail, warn, value, when, pipeline and step as links), a small trend, an empty state explaining checks are pipeline steps.
2. Lineage tab (tables, views, volumes, models, feature views, endpoints): left-to-right graph with a small dependency-free SVG layout, depth 1 to 3, node click opens the object, edge click shows the run or pipeline (name, when, who), hidden nodes simply absent, empty state.
3. Mock layer until `cx-quality-check-step` and `cx-lineage` are integrated.

## Out of scope
Alerts (T-BI), server code.

## Done when
The e2e step opens a table's Lineage tab.
- `notes/ag-quality-lineage-pages-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
