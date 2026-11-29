# AG UI Backend Needs

Items needed from the Data or Agents servers so the console never fakes unsupported behavior:

1. **Compute — AI Agent Sandboxes (`sandbox` compute kind)**:
   - Currently `GET/POST /api/v1/workspaces/{ws}/compute/targets` only supports `kind: "serverless" | "agent"` (SQL serverless warehouses and connected Data machines running gVisor).
   - To support a dedicated **Sandboxes** compute type/tab for AI Agents (isolated code execution / browser / workspace sandboxes), the Data or Agents server needs a `sandbox` compute kind (or dedicated `/sandboxes` resource) with lifecycle (`start`/`stop`/`idle_timeout`), image/runtime, and agent binding.

2. **Superset Frame Bridge (`server/src/work/superset/door.rs`)**:
   - Because Superset runs cross-origin on `s-<ws>.<base>`, `web/` cannot inject CSS into its `contentDocument`.
   - Thin scrollbar CSS (`::-webkit-scrollbar` / `scrollbar-width: thin`) and disabling the `SQL` nav item for workspace `viewer` role need to be added in `server/src/work/superset/door.rs`.
   - Active filter pills (like `All` on Superset Home) show a dark inner background box behind the text inside the violet pill due to `door.rs` CSS rules.

4. **MLflow Frame Bridge (`server/src/ai/mlflow/door.rs`)**:
   - `door.rs` hides MLflow's `#/settings` sidebar link (`display: none !important`), which leaves an empty footer divider line at the bottom of MLflow's inner sidebar. Hide the empty footer/divider container in `door.rs` as well.

3. **Unified Jobs & Pipelines (`1..N` Tasks)**:
   - Currently the Data server splits single-task `schedules` (`/api/v1/workspaces/{ws}/schedules`) from multi-step `pipelines` (`/api/v1/workspaces/{ws}/pipelines` + Airflow).
   - Product direction: unify them into one orchestration model where the minimum unit is a **Task** (Python file, SQL query, etc.) and a **Job / Pipeline** is a DAG of `1..N` tasks.
