# 0017: Online model serving and the feature store

Status: proposed 15 Nov 2026. Owner: the lead (runner, relay, security), Codex (modules), Antigravity (pages). Wave B.

## Serving

**Tool:** `mlflow models serve` (MLflow 3.18's pyfunc scoring server, `/invocations`) in a gVisor sandbox on a customer compute target; LLMs are not served here (they are gateway endpoints, 0015).
There is no inbound path to a machine (agents connect out), so the server **relays** requests over the runner's outbound connection.

- **Object:** catalog kind `endpoint` (named `catalog.schema.name`), privileges `CREATE_ENDPOINT`, `EXECUTE` (call it), `MODIFY` (change), SELECT (see). Definition table `endpoint_defs`:
  `{model:"catalog.schema.model", version|alias:"champion", compute:"name"|null, memory_mb:1024, cpu_millis:1000, idle_minutes:15, min_instances:0|1, env:{...}}` (names only; the model's files come from MLflow through the gateway as the owner at start).
- **Routes** (`compute/serving/`, Codex): `GET /api/v1/workspaces/{ws}/serving` (list the caller may see), `GET /serving/{id}` → `{state:"stopped|starting|ready|failed", model, version, compute, replicas, last_request_ms, requests_24h, errors_24h, p50_ms, p95_ms, error|null}`,
  `POST /serving/{id}/start`, `POST /serving/{id}/stop` (MODIFY), `GET /serving/{id}/logs?tail=200`, `POST /serving/{id}/invocations` (EXECUTE; MLflow's JSON in and out: `dataframe_split`, `dataframe_records`, `inputs`; wakes a stopped endpoint and waits up to 60 s, else 503 `starting`).
- **Runner (lead):** new run kind `serve`: a long-running lease (heartbeat, no timeout) that starts the model server in the sandbox, then runs a **relay loop**: `POST /api/v1/agent/serve/{run}/next` (long poll, up to 20 s) returns queued requests `{id, body, content_type}`; the runner forwards each to the local server and answers `POST /api/v1/agent/serve/{run}/respond/{id}`. Idle for `idle_minutes` → the server cancels the run (scale to zero).
- **Usage:** every call is a row (`serving_calls`: endpoint, person, at, latency, status, bytes) for the usage view and budgets; no payloads are kept.

## Feature store

**Tool:** Feast (Apache-2.0) used as a library in sandboxed jobs; the definitions are data, never a `feature_store.yaml` or Python a person wrote on our host.

- **Object:** catalog kind `feature_view` (`catalog.schema.name`), definition table `feature_defs`: `{entities:[{name, key:"user_id", type}], source:"catalog.schema.table", timestamp:"event_ts", features:[{name, type, description}], ttl_hours|null, online:true|false}`. SELECT on the source is needed to create or materialize (checked as the person); reading features needs SELECT on the view.
- **Offline (training):** `POST /api/v1/workspaces/{ws}/features/historical` `{entity_table:"catalog.schema.table", views:["c.s.fv", ...], output:"catalog.schema.table"}` → 202 run: a job runs Feast's point-in-time join over the Iceberg sources and writes the result table (as the person; `table_writes`).
- **Online (inference):** `POST /features/{id}/materialize` (job: Feast `materialize` into the online store, as the owner), `POST /features/online` `{views:["c.s.fv"], entities:[{"user_id": 12}, ...]}` → `{rows:[{...features}]}` (SELECT on each view; one query per call, p95 under 50 ms for 100 keys on the beta host).
  Online store: a Postgres schema named by `LOAMZ_DATA_FEATURE_ONLINE_URL` (the customer's own database); keys and values only. Without it, the routes answer 503 "online store not set up".
- **Lineage:** a materialization records edges source table to feature view; serving a model that names a feature view records view to endpoint (0020).

## Console (Antigravity)

Sidebar AI/ML: **Serving** (list: name, model and version, state dot, requests, p95, Start/Stop; page: Overview with the state and a "Try it" panel posting JSON to `/invocations`, Logs, Usage, Permissions) and **Features** (list of feature views; page: Schema, Source, Materialization history, "Preview" via the online route, Permissions).
Create dialogs write the definition through `POST /securables` (kind `endpoint` or `feature_view` with `definition`).

## Not here

GPU scheduling, autoscaling beyond 0 or 1 replica, canary splits, a managed online store.
