# Track T-CORE: Core, Jobs and platform

Start with one line: `Do tasks/track-core.md.` You are the developer of this whole area: server, console, doors and runner pieces it needs, SDK, deploy, docs. Standing rules: `tasks/README.md`, `docs/process/parallel-work.md`, `docs/process/integrating-a-tool.md`, `docs/product/tracks.md`.

## Reference implementations (read before you write)
Read `docs/process/reference-implementations.md`: it says which file to copy for each step. For this track: All three sections; the shared door comes from `ai/mlflow/door.rs` and `compute/pipelines/door.rs`.

## Mission
The shell, Jobs, the shared door, the hardening of everything the other tracks add, and the platform pieces everyone needs (apps, discovery, cost, Git deploy, SSO).

## Contracts (final; change them by committing to the proposal first)
the platform map; new proposals for wave D

## You own
`ai/mlflow/` and the shared framed-tool door (`kernel/tooldoor/`), `governance/workspaces/ui_session.rs`, settings, state, wiring and integration, migrations squash, deploy roles review; console shell (`WorkspaceShell.tsx`, `route.ts`, `api.ts`), `screens/Jobs*.tsx`, `Run.tsx`; docs and the platform map.

## Work items, in order
Each item that names a brief (`tasks/<name>.md`) is that brief; do not wait for another track, build to the contract with fakes and mocks.
1. Extract the shared framed-tool door from the MLflow and Airflow doors (the first thing: it unblocks `T-BI`, `T-AI` and the others). The doors keep their routes and tests.
2. `jobs-mature` (Jobs list, job page, Run page).
3. `cp-review-doors` (hostile review of doors and plug-ins), then the same review for each new door and the runner changes.
4. Integration: `scripts/integrate.sh` per branch, conflict resolution in the shared files, migration squash, `full-check`, the browser test.
5. Wave D proposals and builds: apps hosting, usage and cost dashboards, discovery (tags, glossary, data products), Git deploy (`loamz.yml`), SSO/SCIM and audit export.

## Interfaces
- You need: every track's hand-off for review.
- You give: the shared door, wiring, integration.

## Working rhythm
One worktree and branch per work item (`task/<name>`), keep `notes/<name>-todo.md`, hand-off `notes/<name>-handoff.md` at the end of each item. Security-sensitive items are marked: ask the lead to review before merge, do not wait idle (start the next item).
When your branch is ready the lead integrates it with `scripts/integrate.sh task/<name>`.

## Track done when
Every work item is integrated, the track's browser step is in `web/e2e/workflow.spec.mjs`, its docs-site page and platform-map row say "built", and a short `notes/track-core-report.md` lists what is not done and why.
