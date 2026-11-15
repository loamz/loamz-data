# 0016: Loamz Agents with Data: tools, triggers, pipelines, traces

Status: proposed 15 Nov 2026. Owner: the lead (Data side) and the Agents repo (Agents side). Wave B.
Loamz Agents (`../loamz-agents`) is its own product: kernel and toolkit (MCP, skills, memory), `knowledge/{documents,enrichment,rag}`, `automation/{pipelines,schedules,triggers}`
(cron, webhooks, conditions), connectors (MCP), evals, the API in `specs/agents/v1`. It reaches Data only through its public API (rule in CLAUDE.md). This proposal is the seam.

## Who does what

- **Event workflows** (an invoice email arrives: fetch it, read it, store the row) are **Agents**: a trigger (webhook, cron, condition), connectors (MCP, e.g. a mailbox), an agent or Agents pipeline that extracts, and a write into Data. Not Airflow.
- **Scheduled data engineering** (load, transform, report) is **Data pipelines (Airflow)**.
- They meet at four seams.

## The four seams

1. **Agents call Data as the person.** Exists: token exchange (`LOAMZ_DATA_AGENT_CLIENTS`); the pair of rights applies. Tools Agents offers from Data: the person's **functions** (`GET /functions`, `POST /functions/{id}/call`), SQL (`POST /sql/statements`), files, and **knowledge search** (0018). Add: a Data **MCP server** at `/api/v1/workspaces/{ws}/mcp` (streamable HTTP, the caller's token) exposing exactly those, so any MCP client (Agents, Claude, Cursor) gets governed Data tools. Lane: Codex (`ai/mcp/`), review by the lead.
2. **Agents start a Data pipeline** with `POST /pipelines/{id}/runs` (0014 addendum), as the person it acts for (EXECUTE needed). Agents side: a pipeline step type `data_pipeline`. Lane: Agents repo.
3. **A Data pipeline calls an agent:** step kind `agent` `{agent:"name", input:{...}, wait:true}`. Data calls Agents with its own service client (`loamz-data`), saying who it is for in a header Agents accepts only from that client (`X-Loamz-On-Behalf-Of: user:<id>`, the pipeline owner, rights as now). Lane: lead (Data side) and the Agents repo (accepting the header); added to `compute/pipelines/model.rs` by Codex after the lead's contract commit.
4. **Traces and evaluations go to MLflow.** Agents sends OTLP to the workspace's MLflow trace endpoint (exists, `ai/mlflow/otlp.rs`) with the person's token; evaluation runs are MLflow runs in an experiment named `catalog.schema.name`. Console: a link from an agent run to its trace.

## Console (Antigravity): the Agents page

Sidebar AI/ML gets **Agents**: list from the Agents API (`GET /api/v1/agents`; `VITE_AGENTS_URL`, the person's own token), each with its tools (Data functions, MCP connectors), last run and a link to chat in loamz-chat;
tabs: Agents, Tools (the person's EXECUTE functions and the Data MCP server address to copy), Triggers (read-only list of `GET /api/v1/triggers/*` with "Run now"), Runs (agent runs with trace links). Not connected: a plain explanation and the address to set.
No Agents code is imported; only its HTTP API, behind `web/src/agents.ts` (exists).

## Not here

Rebuilding RAG strategies in Data (0018), hosting agents (Agents' job), a visual agent builder.
