# Serving and Features pages (branch task/ag-serving-features-pages)

Track: **T-SERVE** (work item; suggested hands: Antigravity). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
People create and watch online model endpoints and feature views, and try them.

## Read first
`docs/proposals/0017-serving-and-features.md` (the Console section and the routes), `web/src/screens/Compute.tsx` (state dots and Start/Stop), `web/src/components/PowerButton.tsx`.

## You own
`web/src/screens/serving/`, `web/src/screens/features/`, `web/src/components/serving/`, `web/src/mocks/serving.ts`. Sidebar AI/ML gets **Serving** and **Features**.

## Rules for this kind of task
Console only. Use the design system (`web/src/design/`, never edit it; rules in `web/src/design/DESIGN.md`): orange = action, violet = selected, icons one size, calm screens.
Every screen has a loading, empty, error and "you can't see this" (404) state, works in light and dark and at phone width. Names, never ids. Build against the shapes in the proposal with a
small mock layer (`web/src/mocks/<area>.ts`, switched on by `?mock=1`) so you do not wait for the server; switch to the real routes when they answer.
Add your sidebar item, route and api functions near the end of `WorkspaceShell.tsx`, `route.ts`, `api.ts`; add a step to `web/e2e/workflow.spec.mjs` when the server side is live.

## Deliverables (one `- [ ]` each in `notes/ag-serving-features-pages-todo.md`)
1. Serving list (name, model and version/alias, state dot, requests 24 h, p95, Start/Stop) and create dialog (pick a registered model from the catalog, version or alias, compute, memory, idle minutes, min instances).
2. Serving page tabs **Overview** (state, replicas, last request, errors, a **Try it** panel: a JSON editor with a sample built from the model signature, Send, response and latency), **Logs** (tail with refresh), **Usage** (calls by day and person), **Permissions**; a stopped endpoint says it wakes on the first call and how long that takes.
3. Features list and create dialog (entities, source table picker, timestamp column, features with types, ttl, online), page tabs **Schema**, **Source** (link to the table), **Materialization** (history, Materialize now), **Preview** (enter entity keys, see values from the online route), **Permissions**, **Lineage** (the shared tab).
4. Mock layer until the server tasks are integrated.

## Out of scope
The server side, the runner.

## Done when
The e2e step is optional until serving is live.
- `notes/ag-serving-features-pages-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
