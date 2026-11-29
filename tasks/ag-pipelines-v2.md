# Pipelines v2, the console part (Antigravity, live with the owner; worktree `../loamz-data-ag-ui`, branch `task/ag-ui`)
Read `CLAUDE.md`, `web/src/design/DESIGN.md`, `tasks/README.md` ("build first, test once"). UI only: never edit `server/`, `specs/`, `deploy/`. Do not fake a feature the API does not have.

Decisions (owner, 2026-11-29): Airflow is the engine and is **hidden**: nothing in the console links to it or frames it; our pages show what it knows, like Databricks Jobs. A **new Job is a pipeline with one step** (`kind` sql or job). `/schedules` stays on the server for now (it has file-arrival and webhook triggers pipelines lack): keep listing the old jobs from it, but create nothing new there. The Airflow UI door is deleted on the server (`/airflow-ui/*` answers 404 once the dev server restarts): remove the console's use of it first.

## A1, now: save your work and catch up
Commit the current changes in a few slices (pipelines list, alerts under BI, lineage, the rest), then `git merge main`. In `WorkspaceShell.tsx` keep main's side: Playground and AI Gateway are no longer console items (they open from MLflow's sidebar).

## A2, now (the data already exists)
- Delete "Open in Airflow" and the framed Airflow page (`AirflowView`, its route, its client code).
- Runs tab: a **steps × runs grid** (rows are steps, columns the last runs, a coloured cell per step; `GET …/pipelines/{id}/runs` returns every step of every run); clicking a cell opens that step's Loamz run (`loamz_run_id` → the existing Run page: result, error, logs); **retry a failed step** and **cancel a run** (`…/runs/{run}/steps/{step}/retry`, `…/runs/{run}/cancel`).
- List: the last run's state per row (`last_run` in the list answer), no extra calls.
- Detail header: the name once (now it is in the title, the breadcrumb and the heading).
- Create dialog: open on a schema the person can write to; with none, say "create a catalog first" (the `workspace` catalog and `system` are kept by Loamz: creating there answers 409/403).
- Side panel (Databricks' right rail): schedule, owner, **failure notification** (`notify`: email or webhook reference, already in the definition and sent by the server).

## A2b, the Runs chart is one grid like Airflow's grid and Databricks' Runs tab (owner, 2026-11-29: the current two boxes do not look right)
One component, not a bar chart above a separate matrix. **Columns are runs** (oldest to newest, same width, aligned): at the top a **duration bar** per run (height by duration, green success, red failed, amber running), directly under it **one row per step** with a small rounded square per run (green, red, grey skipped/upstream_failed, blue running, empty when the step did not run), all sharing the same columns, so a red bar and its red square are one vertical line. Date ticks under the last row (day, and the time on hover), a dashed line for the pipeline's usual duration if you have it. **Hover a column or a square** shows a card like Databricks': step name, run id (copy), started, ended, duration with a small bar, status, trigger (schedule, api, backfill), the parameters it ran with (`params`). **Click** a square opens its Loamz run; a red one also offers Retry. The run list under it stays; clicking a bar selects that run there. Do not show run ids as column titles (they are cut off now: "sche"). No frame and no link to Airflow: this is our own drawing of what Airflow knows, in our tokens. The data is in `GET …/pipelines/{id}/runs` (`duration_ms`, `trigger`, `params`, `steps[].state`, `steps[].loamz_run_id`).

## A3, start now (the spec is committed: `specs/data/v1/openapi.yaml`, look for `params`, `max_active_runs`, `backfills`, `starting`; the server follows within the hour)
Run with parameters (a dialog from `params`), Backfill (from/to), max concurrent runs, the `starting` state (Run disabled with "starting…"), tags if the spec has them. **New job** creates a pipeline with one step (the list still shows old `/schedules` jobs until the lead removes them).

## A4, later
Tasks tab: an editor on React Flow (MIT): Add-step palette (sql, check, job, import, ingest), a form per step, edges by drag, saves the same JSON. One canvas, reused later for agent workflows.

## Done means
`tsc` and `vitest` pass, one browser pass as ana (create, run, grid, retry, notification), commits with short subjects, no trailers. Tell the lead to review and merge.
