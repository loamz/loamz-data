# SQL Lab becomes the SQL editor (branch task/console-sql-lab)

Read `tasks/README.md` first. Console only (`web/`, `docs-site/`); the server half is the lead's. Follow the 2-minute test rule in `CLAUDE.md`.

## Why
Superset's SQL Lab already does what our SQL editor does (tabs, catalog and schema browser, saved queries, query history, results to a chart), and
it now has our compute picker. We use the standard tool and delete our own. Every statement still runs on the Data server as the person.

## What the server gives you (already on main)
- The BI frame is `DashboardsView` (route `dashboards`, `to` = a path inside Superset). `to: "sqllab/"` opens SQL Lab.
- `to: "loamz/sql?sql=…&catalog=…&schema=…"` opens SQL Lab in a new tab with that statement, on that catalog and schema. URL-encode each value.

## Do
1. **Sidebar:** "SQL editor" opens SQL Lab (`dashboards` with `to: "sqllab/"`). It is the active item while the frame is in SQL Lab (`to` starts
   with `sqllab`); "Dashboards" is active otherwise. Keep the sidebar group name BI.
2. **Open in SQL:** the table page's button (`Catalog.tsx`, today `openInEditor`) opens `loamz/sql` with `SELECT * FROM <catalog.schema.table> LIMIT 100`
   and that catalog and schema. The SQL buttons on Compute (`Compute.tsx`) and the Jobs empty state (`Jobs.tsx`) open SQL Lab.
3. **Delete** our editor and what only it used: `screens/SqlEditor.tsx`, `screens/Queries.tsx`, `screens/QueryHistory.tsx`, `sqlTabs.ts`,
   `components/EditorPane.tsx` (check nothing else imports it), the routes `sql`, `queries`, `history` (old links go to SQL Lab), the saved-query
   helpers in `api.ts`, and saved queries in `GlobalSearch.tsx`.
4. **Alerts:** remove the saved-query picker in `AlertDetail.tsx`; an alert takes the SQL typed in it.
5. **Browser test:** `web/e2e/workflow.spec.mjs` step 2 types into our editor (`.cm-content`). Run the same statement in SQL Lab inside the frame
   instead, and check the count.
6. **Docs:** `docs-site/docs/console/shell.md` and any page that describes our SQL editor: SQL Lab is the SQL editor; compute is chosen with the
   button in its toolbar.

Saved queries are not moved: nothing is deployed, so only development data has them.

## Done means
`pnpm exec tsc --noEmit` and `pnpm test` pass; `git grep -n "SqlEditor\|QueryHistory\|savedQueries\|openInEditor" web/src` is empty. On the running
site (port 5180, do not start or stop it), as ana: the sidebar's SQL editor opens SQL Lab; Open in SQL on `nyc.main.trips` opens a new tab with the
statement, and Run returns rows; Compute and Jobs open SQL Lab. Put a table of each action and its result in `notes/console-sql-lab-handoff.md`, with
anything you could not check. Commit on your branch; do not merge.
