# Stability plan: three lanes to a Databricks-level platform

Written for the owner and the three builders (lead, Antigravity, Codex). One lane each; two builders never edit one directory in the same wave.
Rules for everyone are in `CLAUDE.md`, `AGENTS.md` and `tasks/README.md`: open source first, no stand-ins, 404 not 403, every change audited in one
`Uow`, tests under two minutes, nothing pushed by an agent.

## What "stable" means (the five checks; an area is done when all five hold)
1. **Real:** nothing mocked in the product; the focused tests run SQLite and Postgres and hit the real route or tool.
2. **Seen:** a browser step in `scripts/e2e-run.sh` (or the item's handoff table, checked live as ana and bob) for the main path.
3. **Fails well:** limits, retries, timeouts, a lost runner, a stopped dependency: each has a stated answer (a clear message, not a hang), and a test for the likeliest.
4. **Governed:** a caller who may not see it gets 404, it is in the audit log, secrets are references, roles (viewer, analyst, user, admin) are respected.
5. **Run:** a docs page, metrics where it is long-running, backup and upgrade covered (a migration that applies on top of the last one), in `loamz-deploy` if it is a service.

The lead holds the gates: reviews each branch against git (not the report), runs `full-check`, merges, and runs the browser test after merges.

## Lane A: Data engineering (Antigravity, whole feature: server, runner, console)
Order matters; each is a brief in `tasks/`.
1. **Ingestion, rebuilt for real** (`tasks/de-ingestion.md`): connections (admin, secrets by reference), the runner's egress door, dlt `ingest` step and route, a "Bring data in" path in the console. Tested against the dev Postgres, not a fake. The first version was removed as a stand-in.
2. **Notebooks:** Jupyter kernels as a run kind on our compute, through the editor, `import loamz` set up as the person; idle stop; a notebook runs as a job (`nbconvert`).
3. **Python environments:** `uv` per workspace, pinned, picked by jobs, kernels and pipeline steps; cached, with a size limit.
4. **Files arrive, work starts:** a volume trigger (file arrival, with a quiet period) that starts a job or pipeline; incremental load from a volume folder (only new files, remembered) like `COPY INTO`.
5. **Tables you can trust:** Iceberg history and time travel in the Catalog (`AS OF`, restore a snapshot), scheduled maintenance (compact, expire) with a run history, table health (small files, size, last write).
6. **Pipelines to production:** backfill a date range, dependencies between pipelines (data-aware: run when a table changes), SLAs and failure alerts, retries per step, repair from the failed step, Airflow history shown in our pages.
7. **Jobs, finished:** parameters on run-now, repair run, concurrency and overlap rules, run logs kept and trimmed, queue position visible, cost per run.
8. **Quality over time:** expectation results as a trend per table, a quarantine path for failing rows, column-level lineage.

## Lane B: BI and the platform around it (Codex)
1. **System tables** (`tasks/cx-system-tables.md`): audit, runs, usage and lineage as read-only governed tables for admins (Databricks' `system.*`), so cost and activity dashboards are plain Superset, not our code.
2. **Superset production:** Redis cache and async queries for big results, finishing and *running* the `loamz-deploy` role on a real machine, upgrade rule (rerun the spike), dashboards as code (export and import through the API), certified datasets.
3. **Superset reports** (scheduled dashboard emails): decide with the owner; needs a worker identity that is not "anyone", designed first.
4. **Git and as-code:** Git folders in the workspace (0010) and `loamz deploy` from `loamz.yml` (jobs, pipelines, schedules, alerts), with a plan/diff before apply.
5. **SDK, CLI, Terraform:** the Python SDK and a `loamz` CLI generated from the OpenAPI document, kept in step by a test; a Terraform provider for workspaces, grants, compute, jobs.
6. **Discovery and governance:** tags and glossary, data products, popularity and recency in search, classification-driven policies, sharing a table with another organization (Iceberg REST share, read-only, audited).
7. **Operate it:** a second server instance behind one database (the admission lock is built; prove it), metrics and a Grafana board, SLO alerts, a load test inside the budget, secret rotation, audit export to a SIEM, SSO and SCIM through Keycloak.
8. **Apps hosting:** Streamlit and Gradio behind the door, per-app grants.

## Lane C: AI/ML, everything (the lead)
1. **Model versions in the gateway** (`tasks/cx-mlflow-models.md` is the spec): MLflow 3 logged models and `models:/` versions, as the caller. Nothing can be served without it.
2. **Serving, working:** the runner's `serve` kind (fetch the files, `mlflow models serve` in gVisor, relay loop, ready, idle stop), then the Serving page (`tasks/console-serving.md` is the spec), then a real end-to-end: train, register, serve, score, scale to zero.
3. **Feature store:** Feast as a library in sandboxed jobs, definitions as data, offline on Iceberg, online on the customer's Postgres or Redis, feature views as catalog objects with lineage, point-in-time joins, the Features page.
4. **Knowledge, finished:** state and definition on the read route (the page shows "Unknown" now), refresh on change, evaluation sets and a compare view, the graph strategy, grants checked on every retrieval.
5. **Agents (Loamz Agents is the customer of Data's API):** workspace-scoped, secret-free trigger listing (asked of the Agents repo), the `agent` pipeline step, Agents starting pipelines, traces and evaluations into MLflow, the chat surface (reuse loamz-chat's components: person, agent and group chats share one set).
6. **One gateway:** MLflow's own Gateway pages also open inside its frame beside ours; keep ours (budgets per person and access are Loamz's), hide theirs, and make sure an endpoint made in either is seen by both.
7. **Evaluation and judges:** MLflow evaluation, judges and review queues for non-admins (grants are open), a model comparison view, prompt versions with an eval gate.
8. **AI in SQL:** an `ai_query`-style function that calls a gateway endpoint as the person with the budget applied (needs the egress door from lane A, item 1).

## Cross-cutting gates (the lead)
- After every merge: `full-check`, then `scripts/e2e-run.sh` once a day when something landed.
- One restore drill and one upgrade drill (apply every migration on a database from the previous release) before any deploy.
- A hostile review of every new door (identity, egress, kernel relay, serve relay) before it merges: the question is what a person with a valid token and bad intent can reach.
- `loamz-deploy` is committed and run on a real machine once, before more services are added.

## Where we are (2026-11-28) and who owns what

**One rule against double work:** a brief belongs to the one builder named in its first line (`Owner:`) and in the table below. Nobody starts a brief, or an
item of a brief, that names someone else, even if its text is pasted to them. Before starting, check `git worktree list` and this table. A builder who finds
work already done says so and stops. Only the lead changes owners, here.

### Done and merged
Lane A: ingestion (connections, egress door, dlt), notebooks and kernels, jobs mature, alerts, pipelines API and pages, lineage, quality step.
Lane B: system tables, Superset production (code; the `loamz-deploy` role has **never been run on a real machine**), dashboards as code, MCP server, fast tests.
Lane C: model versions, serving in gVisor and its page, feature store (Feast), knowledge (real index, refresh), MLflow Playground through our door,
Agents page against a real Agents server, Agents on Data's gateway and MCP, governed skills and MCP-server registries, agents held to endpoint access.
Gates: full-check holds the build lock and builds like it tests; browser test 27/27 on merged main; upgrade drill from the last release (SQLite) passes.

### Done 2026-11-28 in the Agents plan
P0 (fake pipelines and no-op triggers deleted, placeholders gone, sealing keys can be required) and the first cut of P1 and P2: automations in the Agents repo (schedule, webhook, Data event; each acts as its own Data service principal, a run is started once per event, daily and hourly limits, paused after three failures) and Data's event feed. Merged, focused tests green; the full check and the browser test are still to run. Still to build: the `agent` step in pipelines, the Automations tab (console), more event kinds (alerts, pipeline runs), an audit API in Agents (P3).

### Now (the Agents plan is `docs/product/agents-enterprise-plan.md`: governed foundation first, then the builder)
| Owner | Doing | Where |
|---|---|---|
| Antigravity | **Interactive UI with the owner, page by page** (Agents, Automations, then Serving, Knowledge, Connections), `web/` and `docs-site/` only, tests only at the end (`tasks/ag-agent-builder.md` is its direction). `tasks/ag-agents-read-registries.md` is **parked** (not started) until the lead or Codex takes it after P1 | `../loamz-data-ag-ui` |
| Codex | out until about two hours from 16:30; then P0 secrets and migrations (`tasks/cx-agents-p0.md`) | `../loamz-agents-p0-secrets` |
| Lead | P0 truth: fake pipelines run, no-op triggers, placeholders, fail-closed resume; then P1 identity for background work | `../loamz-agents-p0` |

### Workflows (`docs/product/workflows-plan.md`, approved 2026-11-28)
Airflow stays for data pipelines (made cheaper to scale: deferrable step operator plus a triggerer); agent workflows run on the Agents runtime through an engine-neutral definition and an interpreter, behind a load-test gate that can swap in Temporal. Lead: W0 gate and spikes, then W1 to W4. Owner with Antigravity: W5, the canvas, live. Codex when back: W2/W3 parts and W6 deploy.

### Next, in order
P1 service principals for automations (lead Data side, Codex Agents side), P2 real triggers and a Data event feed, P3 registry and audit API, P4 traces and evaluation, P5 console beside P0-P2, P6 safety, P7 A2A and MCP 2026-07-28. Lane A items 4 and 5 (Antigravity) wait behind P5.

### Not done, and needs the owner
- `loamz-deploy`: 20 uncommitted files, never run on a server. Nothing about deployment is proven until it is.
- Pushes: `loamz-data` main (many merges), `loamz-agents` main. CI has not seen them.
- Light orange button contrast (3.28:1 against 4.5:1) lives in loamz-chat's design system.
