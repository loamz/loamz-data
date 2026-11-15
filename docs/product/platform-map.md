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
