# cx-stabilize Handoff

## Summary & Bug List
1. **Browser E2E (`scripts/e2e-run.sh`, `web/e2e/workflow.spec.mjs`)**:
   - **Fixed**: Added `--strictPort` + log readiness wait for Vite on port 5180; wrote `workspace.id` in `scripts/e2e-seed.py` and verified browser uses the seeded workspace; updated SQL Lab helper (`countInLab`) for Superset's "Add a new tab" / reload on frame stall; fixed strict-mode `getByText("first")` / `"second"` in Pipeline Graph; fixed Alert create/run test to enter `SELECT count(*) AS total FROM nyc.main.trips` (default `nyc.main.orders` does not exist in seeded workspace) and wait for verdict; removed second immediate `Run now` click that raced the live worker.
   - **Added**: Serving, Knowledge, and Connections empty-state checks; `bob` viewer test confirming only Dashboards is visible and `/catalog` redirects back to `/dashboards`.
   - **Result**: `ALL E2E WORKFLOW TESTS PASSED (27/27)!` Dev site (`scripts/dev.sh` in `../loamz-data`) was restarted on port 5180 afterwards.
   - **Product bugs observed**: Superset SQL Lab occasionally stalls on subsequent iframe mounts after query execution without throwing an HTTP/console error (worked around with a single page reload on 15s timeout in `workflow.spec.mjs`).

2. **`scripts/full-check.sh` & `scripts/heavy.sh`**:
   - Held `heavy.lock` once across the entire `full-check.sh` run (`HEAVY_INSIDE=1`) so another worktree's build cannot slip in between `build-tests` and `test-sqlite`/`test-postgres`, while keeping per-stage `timeout 120` budgets.

3. **Agents flaky test (`../loamz-agents`, branch `task/cx-stabilize`, commit `ecb5a932`)**:
   - **Root cause**: `Echo` in `server/agents/tests/agents/test_product_tools.py` bound an ephemeral port with `socket`, closed it, and then passed that port to `uvicorn` (TOCTOU port race on a busy machine), and `__enter__` silently returned if `self.server.started` timed out.
   - **Fix**: Pass `port=0` to `FastMCP`/`uvicorn`, raise `TimeoutError` if startup times out, and read the bound port from `self.server.servers[0].sockets[0].getsockname()[1]`. Passed 5 consecutive `pytest` runs (`6 passed`).

4. **Acting agent access to model endpoints**:
   - **Fix**: Updated `gateway_access::usable_by` + added `gateway_access::is_unrestricted`, wired into `ai/gateway/door.rs` and `ai/gateway/endpoints.rs` so both the person's side and any acting agent's side (`c.sides`) must be allowed (`user:<id>`/`group:<name>` + `sp:<agent>`). Updated `PUT /api/v1/workspaces/{ws}/gateway/endpoints/{id}/access` to accept `sp:<id>` principals alongside `user:<id>` and `group:<name>`, and documented in `docs/proposals/0015-ai-gateway.md`.
   - **How an admin grants it**: Add the agent's service principal (`sp:<client_id>`, e.g. `sp:loamz-agents`) to the endpoint's access list via `PUT /api/v1/workspaces/{ws}/gateway/endpoints/{id}/access` (`{"principals": [{"principal": "sp:loamz-agents", "can": "use"}, ...]}`), and ensure `sp:loamz-agents` is a member of the workspace.
   - **Tests**: `gateway::` passed `10 passed; 0 failed` on SQLite and Postgres.

5. **Upgrade drill (`dbd6d313` -> `task/cx-stabilize`)**:
   - Built `dbd6d313`, initialized a SQLite database (`dbd6d313 readyz OK`), stopped it, and started `task/cx-stabilize` on the same database: `UPGRADE DRILL SQLITE: PASS (readyz 200)` (all migrations applied cleanly, nothing broke).

## What Was Not Run
- Postgres-specific upgrade drill from `dbd6d313` (only SQLite upgrade drill was executed; Postgres schema migrations were exercised by `test-postgres`).
- Full `loamz-agents` test suite beyond `test_product_tools.py`.

## Lead's review
- Items 2 and 4 were also done by the lead (`merge task/lead-stabilize`); those versions are the ones in main. The lead's lock fix also found the real cause of the
  recompiling (`RUSTC_BOOTSTRAP` differed between build and test stages), and the lead's gateway change also syncs MLflow's roles for the person alone (the pair's
  lower standing had removed an admin's MLflow admin role during an agent call). Only the e2e commit and the Agents port-race fix were taken from this branch.
- Browser test re-run on merged main: 27/27 passed.
