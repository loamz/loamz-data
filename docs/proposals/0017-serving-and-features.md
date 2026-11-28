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

## Feature store (built 28 Nov 2026)

**Tool:** Feast **0.68.0** (Apache-2.0, pinned in `server/runner/rootfs/Dockerfile`), used as a library in sandboxed jobs; the definitions are
data, never a `feature_store.yaml` or Python a person wrote on our host. Feast needs pandas below 3, so it is installed in `/opt/feast` with its own
pandas, numpy and pyarrow, and only the feature job scripts look there. Looked at: Hopsworks (AGPL, a platform of its own), Featureform (a server we
would have to govern beside the catalog); Feast is a library, so the catalog, grants and audit stay ours.

- **Object:** catalog kind `feature_view` (`catalog.schema.name`), privileges `CREATE_FEATURE_VIEW`, `SELECT` (read features), `MODIFY` (change,
  materialize), `MANAGE`. Definition table `feature_defs`: `{entities:[{name, key, type: int32|int64|string}], source:"catalog.schema.table",
  timestamp, features:[{name, type, description}], ttl_hours|null, online, connection|null}`, checked on write against the source's real columns.
  Created with `POST /securables`, changed with `PUT /features/{id}`. Code: `server/server/src/compute/features/`.
- **Offline (training):** `POST /api/v1/workspaces/{ws}/features/historical` `{entity_table, timestamp, views, output}` queues a job as the person
  (`inputs`: the entity table and the sources; `table_writes`: the output). Needs `SELECT` on the entity table, each view and each source, and
  `CREATE TABLE` for the output, checked at submit and again at the lease. Feast merges training rows that share their keys and time, so the job
  gives Feast each distinct (keys, time) once and joins its answer back to every training row.
- **Online:** `POST /features/{id}/materialize` queues a job as the person (`MODIFY`, `SELECT` on the source, `USE_CONNECTION`) that Feast runs;
  the newest row of each entity is written to `loamz_features.online (view_id, entity_key, vals, event_ms, written_ms)` in the PostgreSQL database
  of the view's **governed connection**, through the runner's egress door (the password never enters the sandbox). `POST /features/online` (`SELECT`
  on each view) reads it from the server, with its own TLS connection and the same secret by reference at its pinned version; the server applies the
  ttl. The server creates the schema and table before the first materialization and touches nothing else in that database.
  **Changed from the first draft:** a governed connection instead of the setting `LOAMZ_DATA_FEATURE_ONLINE_URL`, so each view's owner chooses a
  database and `USE_CONNECTION` governs it; a view with no connection answers 503.
  **The runner's door and the server follow one address rule** (never link-local or metadata addresses; private only when in `allowed_hosts`;
  plain text only to loopback on the server's side).
- **Drop and erase:** the view's rows are removed from the online store first, by the durable task (it retries until the store answers).
  Changing the keys, source, timestamp, features, connection or `online` removes them too.
- **Lineage:** materialization records source table to view; a point-in-time join records view to output table. Recording view to serving endpoint
  is **not built**: an endpoint's definition does not name feature views, so there is nothing truthful to record yet.
- **Latency:** the goal is p95 under 50 ms for 100 keys; measured values are in `notes/lead-features-handoff.md`.

## Console (Antigravity)

Sidebar AI/ML: **Serving** (list: name, model and version, state dot, requests, p95, Start/Stop; page: Overview with the state and a "Try it" panel posting JSON to `/invocations`, Logs, Usage, Permissions) and **Features** (list of feature views; page: Schema, Source, Materialization history, "Preview" via the online route, Permissions).
Create dialogs write the definition through `POST /securables` (kind `endpoint` or `feature_view` with `definition`). Features is built in
`web/src/screens/features/`.

## Not here

GPU scheduling, autoscaling beyond 0 or 1 replica, canary splits, a managed online store.
