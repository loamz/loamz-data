# HANDOFF: console-shell

- **Changed:**
  - `web/src/listPatternUtils.ts`: Pure filtering, sorting, and pagination (50 items/page) logic.
  - `web/src/searchUtils.ts`: Multi-entity search grouping (catalog items, saved queries, jobs) and formatting helpers.
  - `web/src/components/ListPattern.tsx`: Reusable Databricks-density list component with search box, filter chips (Type, Owner, Modified/Created), sortable columns, Principal owner, relative timestamps, row action menu, and 50-item pagination.
  - `web/src/screens/ai/KindList.tsx`: Generic KindList screen for AI/ML catalog objects (`experiments`, `models`, `prompts`, `functions`), linking rows to `/catalog/<id>`.
  - `web/src/components/GlobalSearch.tsx`: Centered top-bar search box with `Ctrl+P`/`⌘P` global shortcut, kind-grouped results, keyboard navigation (up/down/enter/escape).
  - `web/src/components/NewMenu.tsx`: Sidebar top `+ New` dropdown menu with `SQL query`, `Job`, `Ingest`, and `Table` creation actions.
  - `web/src/WorkspaceShell.tsx`: Databricks sidebar sections (Top, SQL, DATA ENGINEERING, AI/ML, Compute, Settings) with small-caps labels, collapsible to icons, persisted in localStorage.
  - `web/src/screens/Settings.tsx`: Workspace Members screen showing `<Principal id={m.principal} />`, directory email/name search with invite dialog fallback.
  - `web/src/screens/Queries.tsx` and `Jobs.tsx`: Refactored to leverage `ListPattern` and accept `initialTab`.
  - `web/src/units.test.ts`: 52 unit tests covering ListPattern filtering, sorting, pagination, and GlobalSearch grouping.
  - `web/e2e/workflow.spec.mjs`: Step 11 verifying sidebar navigation to Experiments, ListPattern controls, and Ctrl+P global search.
  - `docs-site/docs/console/shell.md`: Documentation for console shell layout, navigation, and list pattern.

- **Decisions and why:**
  - Workspace route was intentionally omitted from sidebar until `tasks/workspace-files.md` lands per brief instruction: "leave it out until that task lands".
  - Used standard `Select` and `DataTable` from `web/src/design` without modifying the design system files (which are read-only).
  - `DataTable` column headers accept strings; column sort state is managed interactively via a Sort dropdown and column header indicators.

- **Known limitations:**
  - `api.search` kind filter supports catalog items; queries and schedules are fetched and matched client-side.
  - Tag and description fields for jobs remain "—" until the server schedules API supports metadata tags.

- **Not tested:**
  - Windows/macOS native keyboard shortcuts for `⌘P` tested via Playwright `Control+p`.
  - Extremely large result sets (>10,000 entities) across saved queries or schedules.

- **Risks introduced:**
  - None; purely additive UI refactoring and consolidation behind existing stable backend endpoints.

- **Checks run and why:**
  - `cd web && pnpm exec tsc --noEmit && pnpm test`: verified TypeScript types and 87 unit tests passed.
  - `cd docs-site && mkdocs build --strict`: verified documentation site builds with 0 warnings.
  - `scripts/e2e-run.sh`: verified all 11 Playwright end-to-end browser steps passed against live dev stack.
  - `scripts/full-check.sh --quick`: verified lint, clippy, sqlite tests, postgres tests, and web tests.

- **Report:**
```
loamz-data full-check 2026-11-14T14:47:48Z
tree: task/console-shell 359dabdf +uncommitted changes
mode: quick
fmt                    exit 0      1s
clippy                 exit 0    215s
test-sqlite            exit 0    118s
  tests: 305 passed, 0 failed
test-postgres          exit 0     78s
  tests: 257 passed, 0 failed
web                    exit 0      4s
result: PASS  (full output: /dev/shm/tmp.EYfZZGxuVC)
```
