# Handoff: SQL Lab becomes the SQL editor (`task/console-sql-lab`)

## What Changed
1. **Sidebar & Frame (`web/src/WorkspaceShell.tsx`, `web/src/screens/DashboardsView.tsx`, `web/src/roles.ts`)**:
   - **SQL editor** under **BI** now opens Superset SQL Lab (`{ screen: "dashboards", ws, to: "sqllab/" }`), hidden for `viewer` role.
   - **SQL editor** is active when `route.screen === "dashboards"` and `route.to` starts with `sqllab` or `loamz/sql`; **Dashboards** is active otherwise.
   - `DashboardsView` now syncs iframe navigation via `popstate` on `superset-place` and reloads the iframe target when `to` changes from outside the frame (e.g., switching between **SQL editor** and **Dashboards** in the sidebar).
2. **Open in SQL (`web/src/screens/Catalog.tsx`, `web/src/screens/Compute.tsx`, `web/src/screens/Jobs.tsx`, `web/src/screens/Run.tsx`)**:
   - Table page button (`Open in SQL`) opens `loamz/sql?sql=...&catalog=...&schema=...` with `SELECT * FROM <catalog.schema.table> LIMIT 100`.
   - `Compute.tsx` (`Query`) and `Jobs.tsx` (`Start from SQL`) open SQL Lab (`sqllab/`).
   - `Run.tsx` breadcrumb for SQL runs links back to SQL editor (`sqllab/`).
3. **Deleted Old Editor & Routes (`web/src/route.ts`, `web/src/api.ts`, `web/src/components/GlobalSearch.tsx`, `web/src/searchUtils.ts`, `web/src/units.test.ts`)**:
   - Deleted `screens/SqlEditor.tsx`, `screens/Queries.tsx`, `screens/QueryHistory.tsx`, `sqlTabs.ts`, `components/EditorPane.tsx`, and `components/SchemaBrowser.tsx`.
   - Removed `sql`, `queries`, `history` routes (old `/sql`, `/queries`, `/history` paths parse to `{ screen: "dashboards", ws, to: "sqllab/" }`).
   - Removed `SavedQuery`, `QueryDraft`, `savedQueries`, `savedQuery`, `saveQuery`, `changeQuery`, `deleteQuery` from `api.ts`, and removed saved queries from `GlobalSearch.tsx` and `searchUtils.ts`.
4. **Alerts (`web/src/screens/alerts/AlertDetail.tsx`)**:
   - Removed the saved-query picker and `queryId` prefill; alerts take typed SQL directly.
5. **Browser Test & Docs (`web/e2e/workflow.spec.mjs`, `docs-site/docs/console/shell.md`, `docs-site/docs/console/sql.md`)**:
   - Updated `workflow.spec.mjs` (Step 2 and Step 7) to run SQL queries in SQL Lab inside the `Dashboards` iframe.
   - Updated `shell.md` and `sql.md` to document SQL Lab as the SQL editor with the compute picker in its toolbar.

## Verification Table (as `ana` on `Main` workspace against `127.0.0.1:8020` via temporary Vite on `5181`, port `5180` untouched)

| Action | Result | Notes |
|---|---|---|
| Sidebar **SQL editor** | Pass | Opens `/dashboards/sqllab%2F`, loads SQL Lab in `iframe[title='Dashboards']`, marks **SQL editor** active (`aria-current="page"`) and **Dashboards** inactive |
| Sidebar **Dashboards** | Pass | Switches back to `/dashboards/welcome%2F`, marks **Dashboards** active and **SQL editor** inactive |
| **Open in SQL** on `nyc.main.trips` | Pass | Opens `loamz/sql?...`, loads SQL Lab tab with `SELECT * FROM nyc.main.trips LIMIT 100` |
| **Run** in SQL Lab on `nyc.main.trips` | Pass | Returned rows (`trip_id`, `pickup_ts`, `distance`, `fare`) |
| **Compute** -> **Query** | Pass | Navigates to `/dashboards/sqllab%2F` |
| Old routes (`/sql`, `/queries`, `/history`) | Pass | Render SQL Lab with **SQL editor** active |
| **Alerts** (`/alerts/new`) | Pass | Saved-query picker removed; SQL editor present |

## What Could Not Be Checked
- **Jobs empty state (`Start from SQL`)**: Not clicked live in the browser (`Main` workspace already had jobs/runs; verified by code inspection and `tsc --noEmit`).
- **Full `scripts/e2e-run.sh` (`workflow.spec.mjs`)**: Updated `workflow.spec.mjs` to use SQL Lab inside the frame, but did not run the full end-to-end suite (`scripts/e2e-run.sh` starts/stops the stack, and we left port `5180` untouched).
- **Port `5180` itself**: Port `5180` is serving the main worktree, not `loamz-data-console-sql-lab`, so live browser checks for this branch ran against `127.0.0.1:8020` via a temporary Vite server on port `5181` (stopped after checks).
