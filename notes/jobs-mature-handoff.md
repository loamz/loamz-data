# Handoff: Jobs Mature (`task/jobs-mature`)

## What Changed
1. **Create a job from a file (`RunFileJobDialog` & `Workspace.tsx`)**:
   - Added [RunFileJobDialog.tsx](file:///home/ravikumar/personal/agent-framework/loamz-data-jobs-mature/web/src/components/RunFileJobDialog.tsx) supporting `.py` and `.sql` workspace files, with output place selection (Volume or Table), timeout, and optional cron schedule.
   - Added **Run** and **Schedule** to `.py`/`.sql` row menus and the open folder toolbar in [Workspace.tsx](file:///home/ravikumar/personal/agent-framework/loamz-data-jobs-mature/web/src/screens/Workspace.tsx).
2. **Jobs list (`Jobs.tsx`)**:
   - Added **All / Mine / Scheduled** segmented tabs, **Name / Last run / Schedule / Run as / Next run** columns, row menu (**Run now**, **Pause/Resume**, **Delete**), and an empty state with **Start from a file** and **Start from SQL** actions.
   - Left a hidden **Pipelines** tab placeholder (`pipelinesOffered = false`) for multi-step DAG workflows (proposal 0009).
3. **Job page (`JobDetail.tsx`)**:
   - Added **Runs**, **Tasks**, **Settings**, and **Permissions** tabs.
   - **Runs**: last-30 duration bar chart + paginated runs table.
   - **Tasks**: script/file view with **Show script** / **Hide script** toggle (fetches workspace file content on demand) and output target.
   - **Settings**: cron, timeout, and **Run as** fields, read-only unless owner.
   - **Permissions**: wired to `AccessList`.
4. **Run page (`Run.tsx`)**:
   - Added 3-stage **RunTimeline** (Queued, Started, Finished with waits and exit code).
   - Added **Run again** action, **ResultGrid** rendering for SQL/tabular results, log auto-follow toggle for running runs, and prominent first error line at the top on failure with a link back to Workspace files.
5. **Runs tab (`Jobs.tsx`) & helpers (`jobRuns.ts`)**:
   - Added **Last 24 hours** status stripe (`LastDayStripe`) above the table and filters by **state**, **person**, **job**, and **time**.
6. **E2E (`web/e2e/workflow.spec.mjs`)**:
   - Added Step 18 covering creating a scheduled job from a workspace `.py` file, running it to succeed, running a broken `.py` file to fail, pausing, and deleting it.

## Note for the Lead (API Gaps)
- **Schedule editing (`JobDetail.tsx` Settings tab)**: There is currently no `PUT /api/v1/workspaces/{ws}/schedules/{id}` or `PATCH` endpoint in `specs/data/v1/openapi.yaml` to update cron, timeout, or `owner` ("Run as") in place. The Settings tab shows the fields (read-only for non-owners) with Save disabled and an explicit notice until that route is added.
- **Schedule permissions (`JobDetail.tsx` Permissions tab)**: `AccessList` calls `/api/v1/workspaces/{ws}/securables/{id}/permissions`. If schedules are not registered in `securables` / `iam` yet, the tab will display the server's error response (no mock fallback).

## What Was Checked / Not Checked
- **Checked**: `cd web && pnpm exec tsc --noEmit && pnpm test` (pass, see final report).
- **Not checked**:
  - `scripts/e2e-run.sh` (requires full Docker/server/runner stack; skipped per instructions to run only web tests while working).
  - Light/dark screenshots in a live browser.
