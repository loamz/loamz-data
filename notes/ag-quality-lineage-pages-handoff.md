# HANDOFF: ag-quality-lineage-pages

- **Changed:**
  - `web/src/components/quality/`: QualityTab and QualityTrend components displaying latest results of checks naming the table, trend dot strips, pass/fail/warn statuses, and empty state explaining checks are pipeline steps.
  - `web/src/components/lineage/`: LineageTab, dependency-free SVG LineageGraph, LineageEdgeDetail inspector panel, and graph layout algorithm (`LineageGraphLayout.ts`) placing nodes left-to-right by topological depth (1 to 3) with direction controls ("both", "up", "down").
  - `web/src/mocks/lineage.ts`: Mock layer providing realistic table quality checks, run histories, and upstream/downstream lineage graphs across tables, views, volumes, models, feature views, and endpoints with `?mock=1` or 404/501 fallback.
  - `web/src/screens/Catalog.tsx`: Quality tab trigger and content (for tables) and Lineage tab trigger and content (for tables, views, volumes, models, feature views, endpoints).
  - `web/src/api.ts`: Added types and client methods `getTableQuality` and `getLineage` calling backend routes with mock fallbacks.
  - `web/src/lineage.test.ts`: Unit tests verifying graph layout layers, coordinate calculations, bezier edge paths, missing endpoint omissions, and mock data generators.
  - `web/e2e/workflow.spec.mjs`: Added E2E step opening table's Quality and Lineage tabs and verifying controls.

- **Decisions and why:**
  - Used native SVG with standard SVG shapes and markers for the lineage graph layout to maintain zero external dependencies while ensuring crisp rendering in both light and dark themes.
  - Designed the Quality trend visualization as a horizontal sequence of status dots (green = pass, red = fail, amber = warn) with tooltips showing run timestamp, evaluated value, and result.
  - Provided interactive edge inspection displaying the pipeline/job name (with link), execution timestamp, principal (`who`), and total run counts as specified in proposal 0020.
  - Clicking any node other than current triggers `onOpen(node.id)` to seamlessly navigate to that securable in the Catalog.

- **Known limitations:**
  - Column-level lineage and OpenLineage export are deferred to a later wave per proposal 0020.
  - Graph layout assumes acyclic dependencies; cycles loop back with an arc offset to prevent overlap.

- **Not tested:**
  - Real server lineage route (`GET /api/v1/workspaces/{ws}/securables/{id}/lineage`) because `cx-lineage` has not yet merged to this branch; the mock fallback covers this until integration.

- **Risks introduced:**
  - None. Console components only mount when their respective tabs are activated.

- **Checks run and why:**
  - `cd web && pnpm exec tsc --noEmit && pnpm test`: Verified TypeScript type checking and all 120 vitest unit tests across 6 suites pass cleanly.
  - `scripts/heavy.sh cargo test --workspace --test it -- quality::`: Verified server-side quality route tests pass on SQLite.
  - `scripts/full-check.sh --quick`: Ran full quick verification across fmt, clippy, test-sqlite (371 tests), test-postgres (328 tests), and web tests; printed PASS.

- **WIRE:**
  - `web/src/screens/Catalog.tsx`:
    - Imports `QualityTab` from `@/components/quality` and `LineageTab` from `@/components/lineage`.
    - `hasLineage` check for `table`, `view`, `volume`, `model`, `feature_view`, `endpoint`.
    - Tab triggers: `{isTable && <TabsTrigger value="quality">Quality</TabsTrigger>}` and `{hasLineage && <TabsTrigger value="lineage">Lineage</TabsTrigger>}`.
    - Tab contents: `<QualityTab ws={ws} tableId={item.id} tableName={item.name} />` and `<LineageTab ws={ws} item={item} onOpen={onOpen} />`.
  - `web/src/api.ts`:
    - Exports `QualityExpect`, `QualityLatestResult`, `QualityCheckItem`, `QualityHistoryItem`, `TableQualityResponse`, `LineageVia`, `LineageNode`, `LineageEdge`, `LineageGraph`.
    - Exports async functions `getTableQuality(ws, tableId)` and `getLineage(ws, id, params)`.
  - `web/e2e/workflow.spec.mjs`:
    - Added step navigating to Quality and Lineage tabs on table `nyc.main.trips` and verifying graph controls.

- **Report:**
```
loamz-data full-check 2026-11-15T15:53:41Z
tree: task/ag-quality-lineage-pages 9a9d4b87 +uncommitted changes
mode: quick
fmt                    exit 0      1s
clippy                 exit 0     61s
test-sqlite            exit 0    107s
  tests: 371 passed, 0 failed
test-postgres          exit 0    173s
  tests: 328 passed, 0 failed
web                    exit 0     17s
result: PASS  (full output: /dev/shm/tmp.tP2nHzdEZs)
```
