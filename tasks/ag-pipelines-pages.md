# Pipelines pages of our own (branch task/ag-pipelines-pages)

Track: **T-DATA** (work item; suggested hands: Antigravity). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
People manage pipelines in our own screens: a list, a page per pipeline with runs, the step graph, the definition and permissions; Airflow's framed UI stays one click away.

## Read first
`docs/proposals/0014-airflow-in-the-console.md` (the Addendum is the contract), `docs-site/docs/console/pipelines.md`, `web/src/screens/AirflowView.tsx`, `web/src/components/PipelineEditor.tsx`, `web/src/screens/Jobs.tsx` (the look to match).

## You own
`web/src/screens/pipelines/`, `web/src/components/pipelines/`, `web/src/mocks/pipelines.ts`. The sidebar item **Pipelines** now opens your list instead of the frame (route `pipelines` = list, `pipelines/<id>` = page, `pipelines-airflow/<path>` = the existing frame).

## Rules for this kind of task
Console only. Use the design system (`web/src/design/`, never edit it; rules in `web/src/design/DESIGN.md`): orange = action, violet = selected, icons one size, calm screens.
Every screen has a loading, empty, error and "you can't see this" (404) state, works in light and dark and at phone width. Names, never ids. Build against the shapes in the proposal with a
small mock layer (`web/src/mocks/<area>.ts`, switched on by `?mock=1`) so you do not wait for the server; switch to the real routes when they answer.
Add your sidebar item, route and api functions near the end of `WorkspaceShell.tsx`, `route.ts`, `api.ts`; add a step to `web/e2e/workflow.spec.mjs` when the server side is live.

## Deliverables (one `- [ ]` each in `notes/ag-pipelines-pages-todo.md`)
1. List: name (catalog path), description, last-run dots (last 5, with duration tooltips), schedule in plain English, owner (Principal), next run, row menu Run now / Pause / Resume; filter by name and state; empty state with "New pipeline" (the existing dialog) and what a pipeline is.
2. Page header: name, state badge, Run now, Pause/Resume, More (Open in Airflow, Change owner, Drop). Tabs **Runs** (table of the last 30 with state, trigger, started, duration, and an expandable row showing each step's state and a link to `/runs/<loamz_run_id>`; a duration bar chart above), **Graph** (steps as nodes left to right by dependency depth, coloured by the latest run's state, click a step for its statement or file and its last Loamz run), **Definition** (the JSON editor of `PipelineEditor.tsx`, read-only without MODIFY; a form-based editor for steps is a stretch goal), **Permissions** and **Audit** (existing components).
3. Retry a failed step and Cancel a run from the Runs tab; Run now asks for nothing; the Pause state is visible everywhere.
4. Sidebar: Pipelines highlighted on all pipeline routes; Search (Ctrl P) finds pipelines (the kind is already searchable).
5. Mock layer for all of `GET/POST /pipelines...` of the addendum until `task/cx-pipelines-api` is integrated.

## Out of scope
The Airflow frame itself (keep `AirflowView.tsx` as is, only re-route), any server code.

## Done when
The e2e step creates a pipeline, opens your list, runs it from the page, watches the step graph turn green.
- `notes/ag-pipelines-pages-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
