# Knowledge pages (branch task/ag-knowledge-pages)

Track: **T-KNOW** (work item; suggested hands: Antigravity). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
People build knowledge bases from their folders and tables, index them, search them and see why a result came back.

## Read first
`docs/proposals/0018-knowledge-bases.md` (all of it), `web/src/screens/Catalog.tsx`, `web/src/components/FilesTab.tsx`, `web/src/components/ImportDialog.tsx` (picker patterns).

## You own
`web/src/screens/knowledge/`, `web/src/components/knowledge/`, `web/src/mocks/knowledge.ts`. Sidebar AI/ML gets **Knowledge**.

## Rules for this kind of task
Console only. Use the design system (`web/src/design/`, never edit it; rules in `web/src/design/DESIGN.md`): orange = action, violet = selected, icons one size, calm screens.
Every screen has a loading, empty, error and "you can't see this" (404) state, works in light and dark and at phone width. Names, never ids. Build against the shapes in the proposal with a
small mock layer (`web/src/mocks/<area>.ts`, switched on by `?mock=1`) so you do not wait for the server; switch to the real routes when they answer.
Add your sidebar item, route and api functions near the end of `WorkspaceShell.tsx`, `route.ts`, `api.ts`; add a step to `web/e2e/workflow.spec.mjs` when the server side is live.

## Deliverables (one `- [ ]` each in `notes/ag-knowledge-pages-todo.md`)
1. List (name, sources, strategies, last indexed, size, state) and a create wizard: name, add sources (volume folder picker with globs, or a table and its text column), choose strategies (hybrid with an embedding endpoint picker, tree, graph with an extractor endpoint picker), Create.
2. Page tabs **Sources** (add/remove, per-source file counts), **Strategies**, **Index** (Index now / Re-index, progress from the run with files done, errors list), **Search** (a box, a strategy selector incl. auto, results as cards with text, source path (opens the file), section, score and which strategy found it; a results-per-strategy comparison view), **Outline** (browse a document's heading tree and read a section), **Permissions**.
3. Plain explanations of what each strategy is good for (two lines each), shown in the create wizard.
4. Mock layer until `task/cx-knowledge` is integrated.

## Out of scope
The Agents repo's retrieval code.

## Done when
The e2e step is optional until the server task is live.
- `notes/ag-knowledge-pages-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
