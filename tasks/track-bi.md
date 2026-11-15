# Track T-BI: Dashboards, BI and alerts

Start with one line: `Do tasks/track-bi.md.` You are the developer of this whole area: server, console, doors and runner pieces it needs, SDK, deploy, docs. Standing rules: `tasks/README.md`, `docs/process/parallel-work.md`, `docs/process/integrating-a-tool.md`, `docs/product/tracks.md`.

## Reference implementations (read before you write)
Read `docs/process/reference-implementations.md`: it says which file to copy for each step. For this track: MLflow section (a tool with its own users and permissions: Superset's security manager plays the role of `loamz_auth.py`), the Airflow door and `AirflowView.tsx` for the frame; spike pattern: `scripts/airflow-spike.sh`.

## Mission
People build charts and dashboards over governed data and get told when a number crosses a line.

## Contracts (final; change them by committing to the proposal first)
0019 (BI, alerts, quality: Dashboards and Alerts parts)

## You own
server `work/alerts/` (alerts, the shared notifier), `deploy/superset/`, the Superset door (`<area>/superset/` on the shared framed-tool door), SMTP settings; console `screens/alerts/`, `DashboardsView.tsx`, `components/alerts/`; SDK `sdk/src/loamz/sqlalchemy/`; deploy role `loamz-deploy/roles/superset`.

## Work items, in order
Each item that names a brief (`tasks/<name>.md`) is that brief; do not wait for another track, build to the contract with fakes and mocks.
1. Superset spike (`scripts/superset-spike.sh`): two people of two workspaces on one Superset with our security manager, decides one instance per workspace or per organization, memory and Redis needs; write the result into 0019. Go or no-go before the rest.
2. `cx-sqlalchemy-driver` (the `loamz://` dialect: charts run as the viewer).
3. Superset identity plug-in and door (the recipe in `docs/process/integrating-a-tool.md`, steps 3 to 8), `ag-dashboards-frame`.
4. `cx-alerts-notify` (alerts and the notifier that jobs, schedules and pipelines reuse) and `ag-alerts-pages`.
5. Superset's own alerts and reports turned off; a short ops doc.

## Using subagents (Antigravity)

Run one subagent per work item: each gets its own worktree and branch (`git worktree add ../loamz-data-<name> -b task/<name> main`), reads its brief and `docs/process/reference-implementations.md`, and works only in the directories that brief lists, so subagents never touch the same files.
You (the parent) keep the contracts, resolve the small shared-file conflicts (`lib.rs`, `route.ts`, `api.ts`, `WorkspaceShell.tsx`, the OpenAPI spec), merge the item branches into the track branch in the order of the list, and run the focused checks once at the end. Give each subagent only its brief's path, not a pasted copy.

## Interfaces
- You need: `T-CORE`'s shared framed-tool door extraction (the first thing the lead lands) so the Superset door is small.
- You give: The notifier to `T-DATA` (pipeline failure alerts) and `T-CORE` (jobs).

## Working rhythm
One worktree and branch per work item (`task/<name>`), keep `notes/<name>-todo.md`, hand-off `notes/<name>-handoff.md` at the end of each item. Security-sensitive items are marked: ask the lead to review before merge, do not wait idle (start the next item).
When your branch is ready the lead integrates it with `scripts/integrate.sh task/<name>`.

## Track done when
Every work item is integrated, the track's browser step is in `web/e2e/workflow.spec.mjs`, its docs-site page and platform-map row say "built", and a short `notes/track-bi-report.md` lists what is not done and why.
