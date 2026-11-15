# 0011 Spike: MLflow UI Routes, Governance, and Framing

Status: Stage 1 spike complete (15 Nov 2026).
Accompanies: [0011-mlflow-in-the-console.md](file:///home/ravikumar/personal/agent-framework/loamz-data/docs/proposals/0011-mlflow-in-the-console.md).

Tested against MLflow v3.18.0 run with `--static-prefix /mlflow` behind Caddy (`:8199`), capturing requests across all target screens: experiments list, run page, run compare, trace page, model registry, prompt, and evaluation results.

---

## 1. UI Route Inventory

| Method | Path | Screens / Used For | In `model.rs`? | Read-Only? | Notes / Governance Strategy |
|---|---|---|---|---|---|
| `GET` | `/mlflow/` | Entry / App shell | No (static) | Yes | Serves MLflow single-page application `index.html`. |
| `GET` | `/mlflow/ajax-api/3.0/mlflow/server-info` | App startup | Equivalent (`api/3.0`) | Yes | Returns MLflow server capabilities. Gateway can forward or serve directly. |
| `GET` | `/mlflow/ajax-api/2.0/mlflow/users/current` | App startup | No | Yes | Upstream MLflow auth endpoint. Returns 404 safely when auth is disabled. |
| `GET` | `/mlflow/ajax-api/3.0/mlflow/ui-telemetry` | App startup | No | Yes | MLflow telemetry ping. Can return 404 or empty object `{}`. |
| `GET` | `/mlflow/ajax-api/3.0/mlflow/assistant/config` | App startup | No | Yes | Databricks / MLflow Assistant config. Returns 404 safely if unconfigured. |
| `GET` | `/mlflow/ajax-api/3.0/mlflow/assistant/providers` | App startup | No | Yes | LLM providers list for MLflow Assistant. Can return 404 safely. |
| `GET` | `/mlflow/ajax-api/2.0/mlflow/experiments/search` | Experiments list | No (client uses `POST`) | Yes | UI issues `GET` with query params (`max_results`, `order_by`). Needs workspace rewrite. |
| `GET` | `/mlflow/ajax-api/2.0/mlflow/experiments/get` | Trace page, run compare | Equivalent (`api/2.0`) | Yes | Fetches experiment metadata by `experiment_id`. Governed by catalog workspace scope. |
| `POST` | `/mlflow/ajax-api/2.0/mlflow/runs/search` | Experiments, run page, compare, traces, eval | Equivalent (`api/2.0`) | Yes | Primary search route for runs. Needs experiment_ids scoped to workspace. |
| `GET` | `/mlflow/ajax-api/2.0/mlflow/artifacts/list` | Run compare, run page | No | Yes | Lists artifact files for a run. Needs run workspace authorization check. |
| `POST` | `/mlflow/graphql` | Experiments, run page, traces, eval | No | Yes | **Required by UI.** Executes `MlflowGetExperimentQuery` and `GetRun`. See Section 2. |
| `GET` | `/mlflow/ajax-api/3.0/mlflow/traces/{trace_id}` | Trace detail | Equivalent (`api/3.0`) | Yes | Fetches trace metadata and spans. Governed by trace workspace privacy rules. |
| `GET` | `/mlflow/ajax-api/3.0/mlflow/get-trace-artifact` | Trace detail | No | Yes | Downloads trace span JSON (`traces.json`). Governed by trace workspace check. |
| `POST` | `/mlflow/ajax-api/3.0/mlflow/traces/search` | Traces list | Equivalent (`api/3.0`) | Yes | Searches traces by location/filter. Governed by workspace experiment scoping. |
| `POST` | `/mlflow/ajax-api/3.0/mlflow/traces/metrics` | Experiments list, trace page | No | Yes | Calculates aggregated trace counts over time windows. Governed by experiment scope. |
| `GET` | `/mlflow/ajax-api/2.0/mlflow/traces` | Experiments list | No | Yes | Query-parameter trace listing for recent traces widget. Experiment-scoped. |
| `POST` | `/mlflow/ajax-api/3.0/mlflow/issues/search` | Experiments list | No | Yes | Searches detected GenAI evaluation issues. Scoped to experiment. |
| `GET` | `/mlflow/ajax-api/3.0/mlflow/scorers/list` | Experiments list, eval | No | Yes | Lists custom scorers for experiment. Scoped to experiment. |
| `POST` | `/mlflow/ajax-api/3.0/mlflow/datasets/search` | Trace page, eval | No | Yes | Searches logged evaluation datasets. Scoped to experiment. |
| `GET` | `/mlflow/ajax-api/2.0/mlflow/registered-models/search` | Model registry, prompts | Equivalent (`api/2.0`) | Yes | Lists registered models or prompts (filtered by tags). Scoped to workspace. |
| `GET` | `/mlflow/ajax-api/2.0/mlflow/registered-models/get` | Model registry, prompts | Equivalent (`api/2.0`) | Yes | Fetches model or prompt metadata by name. Scoped to workspace catalog. |
| `GET` | `/mlflow/ajax-api/2.0/mlflow/model-versions/search` | Model registry, prompts, run page | Equivalent (`api/2.0`) | Yes | Searches model or prompt versions. Scoped to registered model in workspace. |

*Note on Gateway status:* `model.rs` currently only matches paths starting with `api/2.0/mlflow/` and `api/3.0/mlflow/traces`. Because the UI requests use `ajax-api/` and `graphql`, none of the UI calls match the existing regex/string prefixes verbatim, though 9 of them are semantic equivalents of built ops.

---

## 2. Does the UI Work if GraphQL Answers 404?

**No.** The UI breaks on core screens if `POST /mlflow/graphql` returns 404:
- **Run page & Experiments list**: In MLflow v3.18.0, the React tracking UI (`MLflow.ExperimentRunTracking`) uses GraphQL queries `MlflowGetExperimentQuery` and `GetRun`. When `/graphql` answers 404, the UI retries 4 times with exponential backoff and remains indefinitely in a loading spinner state. It does **not** fall back to REST `api/2.0/mlflow/runs/get` or `experiments/get`.
- **Run Compare, Model Registry, and Prompts**: These pages do not query GraphQL and continue functioning even if `/graphql` is blocked.
- **Can GraphQL be governed?** Yes. The UI issues only two read-only GraphQL operations:
  1. `MlflowGetExperimentQuery` with variable `input.experimentId`
  2. `GetRun` with variable `data.runId`
  The gateway can inspect the `operationName` and variables in `POST /mlflow/graphql`, authorize that the requested `experimentId` or `runId` belongs to the authenticated workspace (returning 404 if unauthorized or unmapped), and refuse any non-whitelisted operation.

Un-governed non-essential routes (such as `/ajax-api/2.0/mlflow/users/current`, `/ajax-api/3.0/mlflow/assistant/*`, `/ajax-api/3.0/mlflow/ui-telemetry`) can safely answer 404 without degrading the UI.

---

## 3. Static Files and Hiding MLflow's Chrome

### Static File Serving
- Static files under `/mlflow/static-files/*` consist exclusively of compiled web assets: JavaScript bundles (`.js`), stylesheets (`.css`), icons/images (`.svg`, `.png`), and fonts (`.woff2`).
- These assets are built compile-time artifacts containing zero tenant data, user state, or secrets.
- **Conclusion**: Static files can be served straight from MLflow (or reverse-proxied and cached via Caddy) without any tenant data escaping.

### Hiding MLflow's Header and Sidebar
- **Query Parameter**: MLflow v3.18.0 does **not** provide any URL query parameter (such as `?embedded=true` or `?hideHeader=true`) to suppress its chrome.
- **DOM Structure**: In MLflow v3.18.0, the navigation chrome is contained entirely within an HTML5 `<aside>` element (`<aside class="css-1y327wh">`), containing the MLflow logo, version indicator, GenAI/Model training tabs, and experiment navigation. The content sits in `<main class="css-11b20zu">`.
- **Hiding Mechanism**: A tiny CSS injection applied by the Caddy proxy door (e.g. via sub_filter or an injected style element in `index.html`) cleanly suppresses the chrome and expands the view to 100% width:
  ```css
  aside { display: none !important; }
  main { width: 100% !important; max-width: 100% !important; margin: 0 !important; }
  div[class*="css-161l4ti"] { display: none !important; } /* hides MLflow assistant sidebar if open */
  ```

---

## 4. Recommendations for Stage 2

1. **Gateway Whitelist Expansion (`model.rs`)**:
   - Add support for prefix `ajax-api/2.0/mlflow/` and `ajax-api/3.0/mlflow/`, routing them to the existing `Op` handlers.
   - Add handlers for `POST /mlflow/graphql` specifically whitelisting `MlflowGetExperimentQuery` (extracting `experimentId`) and `GetRun` (extracting `runId`), returning 404 for any other query or unauthorized entity.
   - Add handlers for UI-specific read-only routes: `GET artifacts/list`, `GET get-trace-artifact`, `POST traces/metrics`, `POST issues/search`, `POST datasets/search`, `GET scorers/list`, and `GET traces` (2.0 query-param format).
   - Return 404 for `/users/current`, `/assistant/*`, and `/ui-telemetry`.
2. **Door & Session (`deploy/dev/Caddyfile` & `ide.rs`/`editor.rs`)**:
   - Implement `POST /api/v1/workspaces/{ws}/mlflow/session` setting cookie `loamz_ml` (HttpOnly, Secure, SameSite=Strict, Path `/mlflow/`).
   - Caddy routes `/mlflow/static-files/*` directly to MLflow.
   - Caddy routes all `/mlflow/ajax-api/*` and `/mlflow/graphql` requests through `forward_auth` to `/api/v1/mlflow/auth`, copying bearer token to upstream gateway.
   - Inject the 2-line CSS hiding rule into the served `index.html` at the Caddy door.
