# Todo: SQL Lab becomes the SQL editor (`task/console-sql-lab`)

- [x] 1. Sidebar: "SQL editor" opens SQL Lab (`dashboards` with `to: "sqllab/"`), active when `to` starts with `sqllab`; "Dashboards" active otherwise; keep group name BI.
- [x] 2. Open in SQL: `Catalog.tsx` opens `loamz/sql?sql=...&catalog=...&schema=...` with `SELECT * FROM <catalog.schema.table> LIMIT 100`; `Compute.tsx` and `Jobs.tsx` SQL buttons open SQL Lab.
- [x] 3. Delete old SQL editor & unused files/routes/helpers: `screens/SqlEditor.tsx`, `screens/Queries.tsx`, `screens/QueryHistory.tsx`, `sqlTabs.ts`, `components/EditorPane.tsx`, routes `sql`/`queries`/`history` (redirect old links to SQL Lab), saved-query helpers in `api.ts`, and saved queries in `GlobalSearch.tsx`.
- [x] 4. Alerts: remove saved-query picker in `AlertDetail.tsx` (alert takes typed SQL).
- [x] 5. Browser test: update `web/e2e/workflow.spec.mjs` step 2 to run the statement in SQL Lab inside the frame and check the count.
- [x] 6. Docs: update `docs-site/docs/console/shell.md` and `docs-site/docs/console/sql.md` (and any other page describing our SQL editor).
- [x] 7. Verify: `tsc --noEmit`, `pnpm test`, `git grep` check, and live verification on port 5180 as `ana` (with `notes/console-sql-lab-handoff.md` table).
- [x] 8. Commit on `task/console-sql-lab` (no merge, no push).
