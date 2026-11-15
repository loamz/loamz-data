# Platform map

Every capability, the open-source tool behind it, where it stands and who builds it, so nothing is built twice. Waves are in order; a wave's tools go in parallel.
How a tool is added: [integrating a tool](../process/integrating-a-tool.md). Loamz Agents is a separate product that uses Data's public API.

| Capability | Tool (licence) | Status | Wave | Lanes | Notes |
|---|---|---|---|---|---|
| Identity, orgs, groups | Keycloak (Apache-2.0) | built | | lead | |
| Secrets | OpenBao (MPL-2.0) | built | | lead | |
| Governed tables, volumes, catalog, audit | Iceberg, our catalog | built | | lead | |
| SQL and jobs, sandboxes | DuckDB, gVisor | built | | lead | |
| Editor and terminal | OpenVSCode Server (MIT) | built | | lead, Antigravity | notebooks: wave 4 |
| Experiments, models, prompts, traces, evals | MLflow 3.18 (Apache-2.0) | built, framed | | lead | grants for datasets, judges, review queues for non-admins still open |
| Pipelines (batch workflows) | Airflow 3.4 (Apache-2.0) | built, framed | | lead | alerts, run history on drop, custom pages (wave 5) |
| Jobs and schedules | ours | built | | Antigravity (finish, `tasks/jobs-mature.md`) | |
| **AI Gateway and Playground** | MLflow gateway or LiteLLM (MIT) | proposed | 1 | lead, Antigravity, Codex | provider keys in OpenBao, budgets, per-model grants |
| **Loamz Agents connection** | Loamz Agents (ours) | partly (token exchange) | 1 | lead, Agents repo | tools = functions and MCP; traces and evals into MLflow; a pipeline step `agent`; triggers start pipelines |
| **Model serving** (online) | `mlflow models serve` in gVisor | proposed | 2 | lead, Codex | one process per endpoint, scale to zero, grants, usage; LLMs via the gateway |
| **Knowledge bases / RAG** | Loamz Agents retrieval strategies; Data owns sources and grants | proposed | 2 | lead, Agents repo, Codex | vector, hybrid, document tree, graph, SQL; retrieval filtered by the caller's grants |
| **Feature store** | Feast (Apache-2.0) | proposed | 2 | lead, Codex | offline on Iceberg, online on the customer's Postgres or Redis; feature views as catalog objects |
| **BI and dashboards** | Apache Superset (Apache-2.0) | proposed | 3 | lead, Antigravity | our security manager, framed, datasets over governed SQL as the viewer |
| SQL alerts and notifications | ours, one webhook or email path | proposed | 3 | Codex | shared by jobs, pipelines, queries |
| Data quality | checks as pipeline steps | proposed | 3 | Codex | |
| Event workflows (email, webhook, file arrives) | Loamz Agents triggers and connectors (MCP) | in Agents | | Agents repo | writes into Data; can start a pipeline |
| Notebooks | Jupyter kernels on our compute | proposed | 4 | lead, Antigravity | inside the editor |
| Ingestion connectors, federated reads | dlt (Apache-2.0), DuckDB scanners | proposed | 4 | Codex | an import step source; external Postgres and MySQL |
| Lineage | edges from parsed SQL and declared job reads and writes (OpenLineage later) | proposed | 4 | lead | a Lineage tab, shown only where the viewer may see |
| Python environments | uv, per workspace | proposed | 4 | lead | |
| Apps hosting | Streamlit, Gradio behind the door | proposed | 5 | lead, Antigravity | per-app grants |
| Usage and cost dashboards, discovery, tags, glossary | ours | proposed | 5 | Antigravity | |
| Git-based deploy | `loamz.yml`, `loamz deploy` | proposed | 5 | lead | pipelines, jobs, schedules as code |
| SSO, SCIM, audit export | Keycloak | partly | 5 | lead | |

## Execution plan

Build mode ([parallel-work.md](../process/parallel-work.md)): every task below has a brief in `tasks/` and its contract in the proposal named. Agents start with one line: `Do tasks/<name>.md.`
Dependencies are only on the lead's items (doors, runner, spikes); everything else builds to the written contract with mocks and fakes.

| Wave | Task | Lane | Contract | Depends on |
|---|---|---|---|---|
| A | `jobs-mature` (Jobs list, job page, Run page) | Antigravity | its brief | none |
| A | `ag-pipelines-pages` | Antigravity | 0014 addendum | mocks until `cx-pipelines-api` |
| A | `cx-pipelines-api` | Codex | 0014 addendum | none |
| A | `ag-gateway-pages` | Antigravity | 0015 contract | mocks until lead's door and `cx-gateway-usage-budgets` |
| A | `cx-gateway-usage-budgets` | Codex | 0015 contract | none (fake trace source) |
| A | `ag-alerts-quality-lineage-pages` | Antigravity | 0019, 0020 | mocks |
| A | `cx-alerts-notify` | Codex | 0019 | none |
| A | `cx-quality-check-step` | Codex | 0019 | none (owns `pipelines/{model,service}.rs` this wave) |
| A | `cx-lineage` | Codex | 0020 | none |
| A | `cp-review-doors` | Copilot | its brief | none |
| A | lead: shared framed-tool door extraction; gateway door (`ai/gateway/{door,endpoints}.rs`), OpenBao passphrase, grant sync; Airflow Assets link and Triggerer light | lead | 0015 | none |
| B | `cx-serving` + lead: runner `serve` run kind and relay | Codex, lead | 0017 | lead's runner half |
| B | `ag-serving-features-pages` | Antigravity | 0017 | mocks |
| B | `cx-features` | Codex | 0017 | none |
| B | `cx-knowledge` + `ag-knowledge-pages` | Codex, Antigravity | 0018 | `cx-gateway-usage-budgets` (embeddings go through the gateway) |
| B | `cx-mcp-server` | Codex | 0016 | `cx-knowledge` for the search tool (feature-gated) |
| B | `ag-agents-page` and lead + Agents repo: the `agent` step and `X-Loamz-On-Behalf-Of` | Antigravity, lead | 0016 | Agents dev server |
| C | Superset spike and door; `cx-sqlalchemy-driver` | lead, Codex | 0019 | spike result |
| C | Egress door in the runner; `cx-connections-ingest`; Python environments | lead, Codex | 0020 | lead's egress door |
| C | Kernels on the runner (relay shared with serving); `ag-dashboards-connections-notebooks` | lead, Antigravity | 0020 | serving relay |
| D | Apps hosting, usage and cost dashboards, discovery, Git deploy, SSO/SCIM and audit export | lead, Antigravity, Codex | proposals to write when wave C is under way | |

**What goes to each agent today** (they do not conflict: separate directories, see each brief):
- Antigravity, one after another: `jobs-mature`, `ag-pipelines-pages`, `ag-gateway-pages`, `ag-alerts-quality-lineage-pages`.
- Codex, one after another: `cx-pipelines-api`, `cx-gateway-usage-budgets`, `cx-lineage`, `cx-alerts-notify`, `cx-quality-check-step`.
- Copilot: `cp-review-doors`.
