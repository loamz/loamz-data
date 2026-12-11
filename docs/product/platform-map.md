# Platform map

Every capability, the open-source tool behind it, where it stands and who builds it, so nothing is built twice. Waves are in order; a wave's tools go in parallel.
How a tool is added: [integrating a tool](../process/integrating-a-tool.md). Loamz Agents is a separate product that uses Data's public API.

| Capability | Tool (licence) | Status | Wave | Lanes | Notes |
|---|---|---|---|---|---|
| Identity, orgs, groups | Keycloak (Apache-2.0) | built | | lead | |
| Secrets | OpenBao (MPL-2.0) | built | | lead | |
| Governed tables, volumes, catalog, audit | Iceberg, our catalog | built | | lead | |
| SQL and jobs, sandboxes | Polars (`pl.sql`, Polars Nanook), gVisor | built | | lead | |
| Editor and terminal | OpenVSCode Server (MIT) | built | | lead, Antigravity | notebooks: wave 4 |
| Experiments, models, prompts, traces, evals | MLflow 3.18 (Apache-2.0) | built, framed | | lead | grants for datasets, judges, review queues for non-admins still open |
| Pipelines (batch workflows) | Airflow 3.4 (Apache-2.0) | built | | lead, Antigravity | our own screens, quality, lineage, alerts, Airflow history drop |
| Jobs and schedules | ours | built | | Antigravity (finish, `tasks/jobs-mature.md`) | |
| **AI Gateway and Playground** | MLflow gateway (Apache-2.0) | built | 1 | lead, Antigravity, Codex | keys in OpenBao, budgets per person, who may use which model, usage; the Playground is MLflow's own (framed; its calls go through our gateway door, so access, budgets and usage apply); MLflow's gateway administration is not reachable from the frame |
| **Loamz Agents connection** | Loamz Agents (ours) | partly | 1 | lead, Agents repo | token exchange and the Data MCP server (`/workspaces/{ws}/mcp`) built; the console page reads agents and runs; triggers wait for workspace-scoped, secret-free listing in Agents; the `agent` pipeline step and traces and evals into MLflow not built |
| **Model serving** (online) | `mlflow models serve` in gVisor | server half built; no model runs yet | 2 | lead (runner), Codex (`cx-mlflow-models`), Antigravity (`console-serving`) | needs model versions in the gateway first, then the runner; scale to zero, grants and usage are built |
| **Knowledge bases / RAG** | Loamz Agents retrieval strategies; Data owns sources and grants | built in Data (index, search, outline, section) | 2 | Codex, Antigravity | the page shows no state or definition yet (no read route for them); strategies beyond hybrid and tree open |
| **Feature store** | Feast (Apache-2.0) | proposed | 2 | lead, Codex | offline on Iceberg, online on the customer's Postgres or Redis; feature views as catalog objects |
| **BI and dashboards** | Apache Superset 7 (Apache-2.0) | built | 3 | lead, Antigravity | roles, sharing with workspace people, SQL Lab is the SQL editor with our compute picker; not yet deployed (`loamz-deploy` role uncommitted) |
| SQL alerts and notifications | ours, shared SMTP/webhook | built | 3 | Codex, Antigravity | shared by jobs, pipelines, queries |
| Data quality | checks as pipeline steps | built | 3 | Codex, Antigravity | quality tab on tables, expectation conditions |
| Event workflows (email, webhook, file arrives) | Loamz Agents triggers and connectors (MCP) | in Agents | | Agents repo | writes into Data; can start a pipeline |
| Notebooks | Jupyter kernels on our compute | not built (the first version was a stand-in and was removed) | 4 | lead, Antigravity | inside the editor |
| Ingestion connectors, federated reads | dlt (Apache-2.0), Polars scanners | not built (the first version was removed) | 4 | Codex | an import step source; external Postgres and MySQL |
| Lineage | edges from parsed SQL and declared job reads and writes (OpenLineage later) | built | 4 | Codex, Antigravity | a Lineage tab, up/down/both graph view |
| Python environments | uv, per workspace | proposed | 4 | lead | |
| Apps hosting | Streamlit, Gradio behind the door | proposed | 5 | lead, Antigravity | per-app grants |
| Usage and cost dashboards, discovery, tags, glossary | ours | proposed | 5 | Antigravity | |
| Git-based deploy | `loamz.yml`, `loamz deploy` | proposed | 5 | lead | pipelines, jobs, schedules as code |
| SSO, SCIM, audit export | Keycloak | partly | 5 | lead | |

## Execution plan

Work is organised in **tracks**, one developer each ([tracks.md](tracks.md)); each track has a brief `tasks/track-<name>.md` listing its work items in order. Start a developer with one line: `Do tasks/track-<name>.md.`

| Track | First work items (in order) | Wave |
|---|---|---|
| **T-CORE** | shared framed-tool door extraction; `jobs-mature`; `cp-review-doors`; integration | A, continuous |
| **T-DATA** | `cx-pipelines-api` and `ag-pipelines-pages`; `cx-quality-check-step`, `cx-lineage` and their tabs; `cx-alerts-notify` and `ag-alerts-pages`; Airflow polish | A |
| **T-AI** | gateway door and sync; `cx-gateway-usage-budgets`; `ag-gateway-pages`; `cx-mcp-server` | A to B |
| **T-BI** | Superset spike; `cx-sqlalchemy-driver`; Superset door and `ag-dashboards-frame` | A (spike) to C |
| **T-SERVE** | `cx-serving` with the runner relay; `ag-serving-features-pages`; `cx-features` | B |
| **T-KNOW** | `cx-knowledge`; `ag-knowledge-pages`; strategy contract and evaluation set | B |
| **T-DATA** (later) | egress door and `cx-connections-ingest`; kernels and environments; `ag-connections-notebooks` | C |
| **T-AI** (later) | the Agents seams: `agent` step, Agents starting pipelines, traces and evals; `ag-agents-page` | B |
| **T-CORE** (later) | apps hosting, usage and cost dashboards, discovery, Git deploy, SSO/SCIM and audit export | D |

Developer assignment is in [tracks.md](tracks.md#who-takes-which). Waves are only a rough order; tracks start together. Interfaces that could block are listed in [tracks.md](tracks.md#interfaces-between-tracks-so-nobody-blocks) with a stand-in for each.
