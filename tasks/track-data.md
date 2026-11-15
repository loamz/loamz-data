# Track T-DATA: Data paths: pipelines, quality, lineage, ingestion, notebooks

Start with one line: `Do tasks/track-data.md.` You are the developer of this whole area: server, console, doors and runner pieces it needs, SDK, deploy, docs. Standing rules: `tasks/README.md`, `docs/process/parallel-work.md`, `docs/process/integrating-a-tool.md`, `docs/product/tracks.md`.

## Reference implementations (read before you write)
Read `docs/process/reference-implementations.md`: it says which file to copy for each step. For this track: Pipelines section (the module you are extending), `server/runner/src/door.rs` (the egress door follows the catalog and storage doors), and the editor section for kernels.

## Mission
Data engineers move, check and trace data: pipelines they manage in our own pages, checks that stop bad data, lineage, connections to outside systems, notebooks.

## Contracts (final; change them by committing to the proposal first)
0014 (and its addendum), 0019 (data quality), 0020 (lineage, ingestion, notebooks)

## You own
server `compute/pipelines/{overview,quality,model,service}.rs` (not `door.rs`), `governance/lineage/`, `compute/connections/`, the runner's egress door and `kernel` run kind (`server/runner/src/{egress,kernel}.rs`), `compute/kernels/`; console `screens/pipelines/`, `components/lineage/`, `components/quality/`, `components/ingest/`, `screens/settings/Connections.tsx`, `editor-extension/src/kernels.ts`.

## Work items, in order
Each item that names a brief (`tasks/<name>.md`) is that brief; do not wait for another track, build to the contract with fakes and mocks.
1. `cx-pipelines-api` then `ag-pipelines-pages` (our own pipeline screens; the framed Airflow becomes "Open in Airflow").
2. `cx-quality-check-step` and `cx-lineage`, then `ag-quality-lineage-pages`.
2b. `cx-alerts-notify` (alerts and the shared notifier that jobs, schedules and pipelines reuse; server `work/alerts/`, SMTP settings) and `ag-alerts-pages` (`screens/alerts/`, `components/alerts/`). Do it right after item 2; T-BI no longer waits on it.
3. Egress door in the runner (a third Unix socket forwarding only to hosts a connection names, credentials injected by the door) and `cx-connections-ingest` with dlt; `ag-connections-notebooks` for the pages.
4. Kernels on the runner (reuse `T-SERVE`'s relay once it exists) and Python environments per workspace (`uv`), then the notebook surfaces.
5. Airflow polish: hide the Assets link, run a Triggerer or hide its health light, alerts on a failed run through `T-BI`'s notifier, drop and erase of a pipeline's Airflow history.

## Using subagents (Antigravity)

Run one subagent per work item: each gets its own worktree and branch (`git worktree add ../loamz-data-<name> -b task/<name> main`), reads its brief and `docs/process/reference-implementations.md`, and works only in the directories that brief lists, so subagents never touch the same files.
You (the parent) keep the contracts, resolve the small shared-file conflicts (`lib.rs`, `route.ts`, `api.ts`, `WorkspaceShell.tsx`, the OpenAPI spec), merge the item branches into the track branch in the order of the list, and run the focused checks once at the end. Give each subagent only its brief's path, not a pasted copy.

## Interfaces
- You need: `T-SERVE`'s relay for kernels.
- You give: `POST /pipelines/{id}/runs` to `T-AI` (Agents trigger pipelines); lineage edges API and the notifier to every track.

## Working rhythm
One worktree and branch per work item (`task/<name>`), keep `notes/<name>-todo.md`, hand-off `notes/<name>-handoff.md` at the end of each item. Security-sensitive items are marked: ask the lead to review before merge, do not wait idle (start the next item).
When your branch is ready the lead integrates it with `scripts/integrate.sh task/<name>`.

## Track done when
Every work item is integrated, the track's browser step is in `web/e2e/workflow.spec.mjs`, its docs-site page and platform-map row say "built", and a short `notes/track-data-report.md` lists what is not done and why.
