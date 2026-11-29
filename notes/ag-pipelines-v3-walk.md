# Pipelines v3 UX Walk (`ana` on `http://localhost:5180`)

## J1 — "Last night's pipeline failed. Why?"
1. **Pipelines list (`/pipelines`)**:
   - **Expected**: Quick summary counts at top (running, failed in 24h), a **Failed** filter chip, 5 recent-run dots per row, consistent schema path under every name, and compact/collapsed `Create new` strip.
   - **What happened**: No `Failed` filter (`HAS_FAILED_FILTER: 0`), no `recent_runs` dots, no summary strip, `Create new` cards expanded by default alongside duplicate header buttons (`Ingest data`, `New job`, `New pipeline`), and `platform_health` showed description instead of its schema path.
2. **Pipeline Detail → Runs (`/pipelines/:id`)**:
   - **Expected**: Runs chart aligned to the right/full width with sensible bar width; clicking a red failed square opens the failed step's error/log/retry; Run History shows start time, short run number, launched by, duration, status, error first line, params (never raw `manual__2026-…` engine strings).
   - **What happened**: `Run History` showed raw `scheduled__2026-11-29T07:00:00+00:00` / `manual__2026-…` strings; chart bars sat left-aligned in a wide empty space; clicking the failed square did not surface the step error/retry panel (`03_FAILED_PANEL_VISIBLE: false` when `failed` step was clicked or `upstream_failed` wasn't matched).
3. **Step Run → Back**:
   - **Expected**: Opening a step's `Run` page shows error, SQL, logs, and clicking Back (or browser Back) returns cleanly to the pipeline Runs tab with `Pipelines` highlighted in the sidebar.
   - **What happened**: Need to ensure `Run.tsx` breadcrumb/Back returns to the pipeline when coming from a pipeline step run, and `Pipelines` stays highlighted.

## J3 — "Change a step and run it."
1. **Tasks tab**:
   - **Expected**: One **Tasks** tab combining the interactive DAG graph + an Add-task palette (`sql`, `check`, `job`, `import`, `ingest`) + side-panel step editor when clicking a step, plus an **"As code (JSON)"** toggle right inside `Tasks` (not a separate `Definition` tab).
   - **What happened**: `02_TABS` showed 5 tabs (`Runs`, `Graph`, `Definition`, `Permissions`, `Audit`). `Definition` was a separate raw JSON textarea with outdated help text.
2. **Edit → Save → Run now → Live Runs grid**:
   - **Expected**: Edit a step's SQL in the side panel, click Save, click `Run now`, and switch to `Runs` (or watch the new run appear on the right edge of the grid without reloading).
   - **What happened**: Had to switch between `Graph` and raw JSON `Definition` tabs to edit a step.

## Server gaps noticed (`notes/ag-ui-needs.md`)
- `GET /api/v1/workspaces/{ws}/pipelines` now includes `recent_runs` (verified in task brief); failed-in-24h summary counts, "repair from failed step", and inline step logs in 1 call remain server-side items if not yet exposed.

## Re-walk status (J1 & J3)
- [x] **J1**: Pipelines list shows summary strip (`total`, `running`, `failed`), `Failed` filter, `recent_runs` dots, consistent `path` subtitle, collapsed `Create new` after first visit, `sessionStorage` filter persistence on Back. `PipelineDetail` Runs tab right-aligns bars, surfaces `Retry step` on clicking a failed square, and shows clean `#N` + start time + launched-by in Run History (no raw `manual__2026-...`).
- [x] **J3**: Merged `Graph` and `Definition` into one **Tasks** tab (`PipelineTasksTab.tsx`) with Add-task palette (`sql`, `check`, `job`, `import`, `ingest`), interactive DAG, side-panel step editor, `Visual | As code` toggle, and live polling on `Runs` after `Run now`. Zero console/page errors (`ERRORS: NONE`).
