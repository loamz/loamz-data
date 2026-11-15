# Make Jobs feel finished (branch task/jobs-mature)

`git merge main` first. Read `web/src/design/DESIGN.md`, `web/src/screens/Jobs.tsx`, `JobDetail.tsx`, `Run.tsx`, and the Databricks Jobs & Pipelines
screens the owner shared (list, job detail, DAG, add task). Use the design system only (never edit `web/src/design/`). Console work only: the
API is what it is today (`/schedules`, `/runs`, `/imports`, `/sql/statements`); anything that needs a new route goes in a note for the lead.

Where it is thin today, in the order to fix it:
1. **Create a job from a file.** Workspace files (`.py`, `.sql`) get "Run" and "Schedule" in their row menu and in the Open folder tab: a dialog
   with the output place (volume or table), timeout, and optional cron. It makes a run or a schedule through the existing routes.
2. **Jobs list.** Tabs All / Mine / Scheduled, columns Name, Last run (state dot), Schedule, Run as, Next run; filter; empty state with the
   two ways to start (from a file, from SQL). Row menu: Run now, Pause, Delete.
3. **Job page.** Tabs Runs, Tasks, Settings, Permissions. Runs shows the last 30 as a duration bar chart plus a table; Tasks shows what runs
   (script with "Show script", or SQL) and the output; Settings edits cron, timeout and "Run as" (read-only unless owner).
4. **Run page.** State timeline (queued, started, finished with the waits), logs that follow a running run, result table, "Run again", and for a
   failure the first error line at the top with a link to the file.
5. **Runs tab of the Jobs screen.** Filters by state, person, job, time; a stripe of the last day (green, red, running) above the table.
6. Everything has an empty state, an error state and works at phone width. No new colours: orange = action, violet = selected.

Do not build multi-step pipelines (a DAG with dependencies): that is the workflows task (0009, Airflow), done by the lead. Leave a place for it:
a "Pipelines" tab on the Jobs screen that says so and is hidden until the server offers it.

Done when `scripts/e2e-run.sh` has a step that creates a job from a file, runs it, sees it succeed and fail (a broken file), and pauses and
deletes it; `pnpm test` and types pass; screenshots (light and dark) of each screen above are in the PR text.
