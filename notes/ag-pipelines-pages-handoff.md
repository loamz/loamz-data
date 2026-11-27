# HANDOFF: ag-pipelines-pages

- **Changed:**
  - `web/src/mocks/pipelines.ts`: Comprehensive mock layer and in-memory store covering `GET /pipelines`, `GET /pipelines/{id}`, `GET /pipelines/{id}/runs`, `POST /pipelines/{id}/runs`, `POST .../runs/{run}/cancel`, `POST .../runs/{run}/steps/{step}/retry`, `PUT .../pause`, and `PUT .../resume`, activated by `?mock=1` or automatic fallback when backend routes 404.
  - `web/src/api.ts`: Appended overview types and API client methods (`listPipelines`, `getPipelineDetail`, `listPipelineRuns`, `runPipeline`, `cancelPipelineRun`, `retryPipelineStep`, `pausePipeline`, `resumePipeline`).
  - `web/src/route.ts`: Added route definitions and parsing for `pipelines` (list), `pipeline` (detail page with id), and `pipelines-airflow` (framed Airflow view with subpath).
  - `web/src/WorkspaceShell.tsx`: Wired `PipelinesList`, `PipelineDetail`, and `AirflowView` under lazy loading; updated sidebar item to highlight across all three pipeline routes.
  - `web/src/searchUtils.ts`: Integrated `pipeline` kind into global Ctrl+P search with "Pipelines" grouping and routing to `/pipelines/<id>`.
  - `web/src/components/pipelines/PipelineBits.tsx`: Shared UI components for execution status badge (`PipelineStatusBadge`), pause state badge (`PipelinePauseBadge`), last-5 run dots with duration tooltips (`PipelineStatusDots`), and plain-English cron schedule translation.
  - `web/src/components/pipelines/PipelineDurationChart.tsx`: Run duration bar chart displaying the last 30 runs, color-coded by status, with tooltips and run selection.
  - `web/src/components/pipelines/PipelineGraph.tsx`: Dependency graph with stages ordered left-to-right by topological depth, nodes colored by latest run status, and interactive step detail drawer with Loamz run links.
  - `web/src/components/pipelines/PipelineRunsTab.tsx`: Run history table with expandable step execution breakdown, Loamz run links (`/runs/<id>`), and cancel run / retry step actions.
  - `web/src/components/pipelines/PipelineAuditTab.tsx`: Audit trail tab tracking pipeline lifecycle events (`create`, `update`, `run`, `cancel`, `pause`, `resume`).
  - `web/src/components/pipelines/PipelineNewDialog.tsx`: Dialog to create new pipelines into available schemas.
  - `web/src/screens/pipelines/PipelinesList.tsx`: Complete pipelines list screen with search, active/paused filter, last-run dots, owner, next run, row menu (Run now, Pause, Resume), and empty states.
  - `web/src/screens/pipelines/PipelineDetail.tsx`: Pipeline detail page with header (Run now, Pause/Resume, More menu for Airflow / Change owner / Drop), and tabs for Runs, Graph, Definition, Permissions, and Audit.
  - `web/src/components/PipelineEditor.tsx` & `web/src/screens/AirflowView.tsx`: Updated routes to point to `pipelines-airflow` for the framed Airflow interface.
  - `web/src/units.test.ts`: Added 10 new unit tests verifying DAG depth computation, schedule formatting, status dot colors, route parsing, search hit linking, and mock store operations.
  - `docs-site/docs/console/pipelines.md`: Documented the new Pipelines list, detail page, tabs, and Airflow integration.
  - `web/e2e/workflow.spec.mjs`: Updated Step 14 to verify navigation to the new Pipelines list, pipeline detail page with step graph, and framed Airflow access.

- **WIRE:**
  - `web/src/route.ts`:
    - `| { screen: "pipelines"; ws: string }`
    - `| { screen: "pipeline"; ws: string; id: string }`
    - `| { screen: "pipelines-airflow"; ws: string; to: string }`
    - `if (parts[0] === "pipelines-airflow") return { screen: "pipelines-airflow", ws, to: parts.slice(1).join("/") };`
    - `if (parts[0] === "pipelines") { if (parts[1]) return { screen: "pipeline", ws, id: parts[1] }; return { screen: "pipelines", ws }; }`
    - `case "pipelines": return "/pipelines";`
    - `case "pipeline": return \`/pipelines/\${encodeURIComponent(r.id)}\`;`
    - `case "pipelines-airflow": return \`/pipelines-airflow\${r.to ? \`/\${r.to.split("/").map(encodeURIComponent).join("/")}\` : ""}\`;`
  - `web/src/WorkspaceShell.tsx`:
    - `const PipelinesList = lazy(() => import("./screens/pipelines/PipelinesList").then((m) => ({ default: m.PipelinesList })));`
    - `const PipelineDetail = lazy(() => import("./screens/pipelines/PipelineDetail").then((m) => ({ default: m.PipelineDetail })));`
    - `{ to: { screen: "pipelines", ws }, label: "Pipelines", icon: Workflow, active: ["pipelines", "pipeline", "pipelines-airflow"].includes(route.screen), show: true, group: "data" }`
    - `{route.screen === "pipelines-airflow" && <AirflowView ws={ws} to={route.to} />}`
    - `{route.screen === "pipelines" && <PipelinesList ws={ws} me={me} />}`
    - `{route.screen === "pipeline" && <PipelineDetail ws={ws} id={route.id} me={me} />}`
  - `web/src/api.ts`:
    - Exported types `PipelineRunState`, `PipelineStepState`, `PipelineTrigger`, `PipelineLastRun`, `PipelineSummary`, `PipelineStepRun`, `PipelineRun`, `PipelineDetail`
    - Exported functions `listPipelines`, `getPipelineDetail`, `listPipelineRuns`, `runPipeline`, `cancelPipelineRun`, `retryPipelineStep`, `pausePipeline`, `resumePipeline`
  - `web/src/searchUtils.ts`:
    - `pipeline: 5.5` in `KIND_PRECEDENCE`
    - `pipeline: "Pipelines"` in `KIND_GROUP_NAMES`
    - `const path = hit.kind === "pipeline" ? \`/pipelines/\${encodeURIComponent(hit.id)}\` : \`/catalog/\${encodeURIComponent(hit.id)}\`;`

- **Decisions and why:**
  - Placed fallback mock handling in `web/src/api.ts` so frontend development works seamlessly either with `?mock=1` or when the backend service returns 404 before `task/cx-pipelines-api` integration.
  - Used topological depth calculation (`computeStepDepths`) for arranging DAG nodes into stages left-to-right, supporting linear chains, diamonds, and isolated steps cleanly.
  - Maintained Airflow's framed UI under `/pipelines-airflow/<path>` accessible via "Open in Airflow", satisfying requirement 2 and preserving backward compatibility for deep links.

- **Known limitations:**
  - Step graph layout currently renders horizontal columns of stages; full pan/zoom canvas can be added in a future enhancement if pipelines exceed 50 nodes.
  - Step definition editing is JSON-based via `PipelineEditor.tsx`; form-based step editing remains a stretch goal.

- **Not tested:**
  - Real Airflow step retry with hundreds of cascading downstream steps; covered by unit tests on topological depth and mock step retry.

- **Risks introduced:**
  - None; purely additive console screens and routing. Existing Airflow frame routes remain fully functional.

- **Checks run and why:**
  - `cd web && pnpm exec tsc --noEmit && pnpm test`: verified TypeScript types and 112 unit tests pass.
  - `cd docs-site && mkdocs build --strict`: verified documentation site builds with 0 warnings.
  - `scripts/full-check.sh --quick`: verified format, clippy, SQLite tests (365 passed), PostgreSQL tests (317 passed), and web tests pass.

- **Report:**
```
loamz-data full-check 2026-11-15T14:43:28Z
tree: task/ag-pipelines-pages 8117cace
mode: quick
fmt                    exit 0      1s
clippy                 exit 0    193s
test-sqlite            exit 0    240s
  tests: 365 passed, 0 failed
test-postgres          exit 0     66s
  tests: 317 passed, 0 failed
web                    exit 0      9s
result: PASS  (full output: /dev/shm/tmp.kKWsINbx4i)
```
