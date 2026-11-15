# HANDOFF: ag-alerts-pages

- **Changed:**
  - `web/src/mocks/alerts.ts`: Complete mock layer and store for alerts API covering `GET/POST /alerts`, `GET/PUT/DELETE /alerts/{id}`, `POST /alerts/{id}/check`, `PUT /alerts/{id}/pause|resume`, `GET /alerts/{id}/history`, condition evaluation (`evaluateCondition`), and notify summary formatting (`formatNotifySummary`), activated by `?mock=1` or automatic 404 fallback.
  - `web/src/api.ts`: Exported alerts domain types and client functions (`listAlerts`, `getAlert`, `createAlert`, `updateAlert`, `deleteAlert`, `checkAlert`, `pauseAlert`, `resumeAlert`, `getAlertHistory`).
  - `web/src/route.ts`: Added route definitions and parsing for `alerts` (list), `alert` (detail/edit with id), and `alert-new` (create alert, optionally prefilled from a query id).
  - `web/src/WorkspaceShell.tsx`: Wired `AlertsList` and `AlertDetail` with lazy loading; added sidebar navigation item under SQL group (`label: "Alerts"`, `icon: Bell`) and active route mapping.
  - `web/src/components/EditorPane.tsx`: Added "Alerts" tab to SQL Editor's left pane, displaying workspace alerts with live health status dots and direct navigation to alert details and the list.
  - `web/src/components/alerts/AlertBits.tsx`: Shared UI components for visual alert status dot (`AlertStateDot`), verdict badges (`AlertVerdictBadge`), condition formatting (`formatCondition`), and schedule translation (`formatCadence`).
  - `web/src/components/alerts/AlertConditionBuilder.tsx`: Condition builder supporting threshold operators (`>`, `>=`, `<`, `<=`, `==`, `!=`) and row checks (`rows_exist`, `no_rows`), column selection, and live plain-English summary.
  - `web/src/components/alerts/AlertCadencePicker.tsx`: Cadence picker supporting presets (15-min, hourly, daily, weekdays, interval) and custom cron/interval expressions with live plain-English translation.
  - `web/src/components/alerts/AlertNotifyEditor.tsx`: Notification channel configuration supporting webhooks (secret references) and email distribution lists.
  - `web/src/screens/alerts/AlertsList.tsx`: Alerts list screen using `ListPattern` with name, status dot (OK/Triggered/Error/Paused), last checked timestamp, schedule, owner, notify summary, search, and row actions (Run now, Pause/Resume, Edit, Delete).
  - `web/src/screens/alerts/AlertDetail.tsx`: Comprehensive alert create/edit and detail page featuring saved query picker, interactive SQL code editor, condition builder, cadence schedule, notify settings, Run now button with live verdict display, execution history tab, pause/resume controls, and 404/loading/error states.
  - `web/src/units.test.ts`: Added 9 new unit tests covering condition evaluation across all operators, notification formatting, condition text formatting, route parsing, href generation, and mock store operations.
  - `docs-site/docs/console/sql.md`: Added documentation for the Alerts feature in the SQL console.
  - `web/e2e/workflow.spec.mjs`: Added Step 15 verifying navigation to `/alerts`, alert creation, and running an alert to verify the condition verdict.

- **WIRE:**
  - `web/src/route.ts`:
    - `| { screen: "alerts"; ws: string }`
    - `| { screen: "alert"; ws: string; id: string }`
    - `| { screen: "alert-new"; ws: string; queryId?: string }`
    - `if (parts[0] === "alerts") { if (parts[1] === "new") return { screen: "alert-new", ws, queryId: new URLSearchParams(typeof window !== "undefined" ? window.location.search : "").get("query") ?? undefined }; if (parts[1]) return { screen: "alert", ws, id: parts[1] }; return { screen: "alerts", ws }; }`
    - `case "alerts": return "/alerts";`
    - `case "alert": return \`/alerts/\${encodeURIComponent(r.id)}\`;`
    - `case "alert-new": return r.queryId ? \`/alerts/new?query=\${encodeURIComponent(r.queryId)}\` : "/alerts/new";`
  - `web/src/WorkspaceShell.tsx`:
    - `Bell` from `lucide-react`
    - `const AlertsList = lazy(() => import("./screens/alerts/AlertsList").then((m) => ({ default: m.AlertsList })));`
    - `const AlertDetail = lazy(() => import("./screens/alerts/AlertDetail").then((m) => ({ default: m.AlertDetail })));`
    - `{ to: { screen: "alerts", ws }, label: "Alerts", icon: Bell, active: ["alerts", "alert", "alert-new"].includes(route.screen), show: true, group: "sql" },`
    - `{route.screen === "alerts" && <AlertsList ws={ws} me={me} />}`
    - `{route.screen === "alert" && <AlertDetail ws={ws} id={route.id} me={me} />}`
    - `{route.screen === "alert-new" && <AlertDetail ws={ws} queryId={route.queryId} me={me} />} `
  - `web/src/components/EditorPane.tsx`:
    - `type Pane = "catalog" | "queries" | "alerts" | "history";`
    - `<TabsTrigger value="alerts">Alerts</TabsTrigger>`
    - `{pane === "alerts" && <AlertsPane ws={ws} refreshKey={refreshKey} />}`
  - `web/src/api.ts`:
    - Exported types `AlertOperator`, `AlertState`, `AlertVerdict`, `AlertCondition`, `AlertNotify`, `Alert`, `AlertDraft`, `AlertHistoryEntry`, `AlertCheckResult`
    - Exported functions `listAlerts`, `getAlert`, `createAlert`, `updateAlert`, `deleteAlert`, `checkAlert`, `pauseAlert`, `resumeAlert`, `getAlertHistory`, `evalCondition`, `formatAlertNotify`

- **Decisions and why:**
  - Integrated mock fallback in `web/src/api.ts` so the alerts UI functions immediately in development and testing both with `?mock=1` and when backend `/alerts` routes return 404 prior to merging `task/cx-alerts-notify`.
  - Added an Alerts tab into `EditorPane.tsx` directly inside the SQL editor left pane as specified in the brief, while also providing a dedicated Sidebar entry under SQL and route `/alerts` for complete visibility.
  - Implemented full condition evaluation logic supporting `>`, `>=`, `<`, `<=`, `==`, `!=`, `rows_exist`, and `no_rows` with numeric and string comparisons and automatic fallback to the first result column if not specified.
  - Provided live result previews and result row inspection when testing or running alerts so users immediately see which row/value satisfied or failed the condition.

- **Known limitations:**
  - Multi-condition boolean logic (e.g. AND / OR chains) is not yet supported by proposal 0019 (conditions evaluate a single expression on the first row).
  - Webhook delivery verification relies on the backend notifier service in `task/cx-alerts-notify`.

- **Not tested:**
  - E2E testing with real live SMTP delivery or external webhook relays (covered by server-side integration tests in `task/cx-alerts-notify`).

- **Risks introduced:**
  - None; purely additive console screens, components, mock layer, and non-conflicting shared routing hooks.

- **Checks run and why:**
  - `cd web && pnpm exec tsc --noEmit && pnpm test`: verified TypeScript types and 121 vitest tests pass cleanly.
  - `cd docs-site && mkdocs build --strict`: verified documentation site builds with 0 errors.
  - `scripts/full-check.sh --quick`: verified workspace formatting, Rust clippy, SQLite tests (371 passed), PostgreSQL tests (328 passed), and web tests pass.

- **Report:**
```
loamz-data full-check 2026-11-15T15:54:13Z
tree: task/ag-alerts-pages 8e35382f
mode: quick
fmt                    exit 0      1s
clippy                 exit 0    109s
test-sqlite            exit 0    177s
  tests: 371 passed, 0 failed
test-postgres          exit 0    113s
  tests: 328 passed, 0 failed
web                    exit 0      5s
result: PASS  (full output: /dev/shm/tmp.EInoyzyr3z)
```
