Owner of the plan: the lead. Approved by the owner 2026-11-28. Items below name their builder; nobody starts an item that names someone else.

# Agents, built and stabilised for enterprises (end of 2026)

## Context
The Agents section is where Loamz Data meets Loamz Agents. Today it is the weakest part of the product: a four-field modal over an Agents server whose
automation side is partly stubs. The owner wants a great enterprise plan, using the current way of building agents. **Decisions (owner):**
- **Governed foundation first**, then capabilities.
- The builder here is **a union**: general agents (as in Loamz Chat) **plus workflows and automations**. Chat's builder is a different kind (personal
  agents), so its pieces are reused, not copied whole.
- Carried over: Loamz Agents is the only runtime; only MLflow's safe features; Data depends on no Agents code (HTTP only); one owner per brief.

The earlier plan (Phases 0-2: holes, Agents works with Data, registries) is **done and merged**; this plan continues from it and replaces its Phases 3-5.

## What the industry bar is (Nov 2026; vendor sources, verify dates before quoting)
- **Registry + identity + gateway** is the enterprise pattern: Google Agent Registry/Gateway GA Jun 2026 and Agent Identity; Microsoft Agent 365 with Entra Agent ID
  (every agent gets an identity, owner, lifecycle); AWS AgentCore Identity, Policy and Registry. Databricks Agent Bricks: supervisor agents with
  on-behalf-of auth, Unity Catalog governance, MLflow judges on test sets and live traffic, human review.
- **MCP 2026-07-28** is current: stateless core (no session handshake), stable enterprise-managed authorization, MCP Apps and Tasks as extensions.
  **A2A 1.0** (150+ organisations) for agent-to-agent; its hosting is reported to be moving to the Agentic AI Foundation (conflicting reports).
  **Agent Skills** (`SKILL.md`) is an open standard in that Foundation (supply-chain warnings: hundreds of malicious skills reported).
- **OWASP Top 10 for Agentic Applications 2026** and the Non-Human Identity list are the review checklist. **OpenTelemetry GenAI conventions** (`invoke_agent`,
  `chat`, `execute_tool` spans) are still "development": pin a version.
- **Durable execution** for long human waits (Temporal, LangGraph checkpoints). **EU AI Act** high-risk rules are being delayed to Dec 2027 (adoption unclear): build logging and human oversight anyway.

## What we have (read from code) and the gaps
| Area | Today | Gap to close |
|---|---|---|
| Runtime | ReAct loop, streaming, cancel, **event-sourced journal with leases, durable approvals**, risk levels, sub-agents (`ask_agent`), groups | Orphan-child policy unfinished; no per-agent max steps, budget or risk cap in the definition |
| Identity | Tenant on every store; RFC 8693 exchange; interactive pair rule in Data | **Run credentials live in memory only: a resumed run acts with nothing**; background work has no designed identity; no service principals for agents; chat bridge uses its own token |
| Automation | Schedules run (lease, retry, auto-pause) | **Triggers never execute** (`handle_incoming` returns "handled"; no cron/interval trigger firing; `condition` has no executor); **`pipelines.run` returns fake success** |
| Governance | GDPR erase registry; run journal | **No queryable audit API**; no registry fields (owner, risk tier, status, draft/published); no upgrade path (**no migrations**; each store makes its tables) |
| Secrets | Webhook secrets hashed | **Connector and workspace OAuth tokens stored in plain text** (`TODO: encrypt`); `"sk-placeholder"` key in the provider factory (stand-in) |
| Safety | Guardrail middleware, sandbox (nsjail/gVisor), network deny | Injection check is 13 regexes; no tool-output isolation, memory-write audit or egress allow-list per tool |
| Observability | OTel API, run records, usage and cost, feedback | No export to MLflow; `EvalRunner` and judges exist but **no server feature uses them** |
| Interop | MCP client, Data MCP, MCP Apps | No A2A agent card; Data's MCP door predates the stateless spec |
| UX | Chat has the personal-agent builder; Data has a naive modal | Union builder; Automations surface; shared UI kit (`loamz-agents-ui`: `@loamz/conversation` not started) |

## Design decisions
1. **No flow engine of ours.** Fixed flows are Data **pipelines (Airflow)** with a new `agent` step; reacting to events is **subscriptions** executed by Agents
   (a real trigger executor). An Automation is `When` (schedule, webhook, Data event, another agent) then `Do` (run an agent, run a pipeline, call a function).
   A "flow" picture is a read-only view derived from subscriptions.
2. **Two kinds of run identity.** *Interactive:* the person and the Agents service, the pair rule (exists). *Background (schedule, event):* the automation's **own
   service principal**, with explicit grants an admin gave, never a person's token and never more than its grants. Resuming a run re-exchanges for its identity; if it
   cannot, it **fails closed with a clear message**.
3. **The agent list is the registry:** owner, workspace, status (draft, published, paused, retired), risk tier, model, tools, limits, last run; admin view per workspace;
   every change audited; suspend and retire.
4. **UI:** extract the builder and chat pieces into `loamz-agents-ui` (`@loamz/conversation`, an agent-builder package) so Data and Chat use one code; until the kit is
   tagged, Data copies by a sync script as it does the design system. The Agents section has **Agents** and **Automations** tabs. Data's console talks to Agents over HTTP only.
5. **Knowledge:** agents use Data's `knowledge_search`; Agents' own library is not extended (unfinished parts are removed or kept personal-only).

## Phases (one owner per item; names are lanes, Codex is back in about 2 hours)
**P0: Truth and holes (Agents repo; Codex, lead reviews).** Remove stand-ins: `pipelines.run` fake success and trigger no-op either execute or return 501 and are hidden;
drop `sk-placeholder` and the summary placeholder; encrypt connector and OAuth tokens (secrets by reference in OpenBao); resumed run without credentials fails closed;
add versioned migrations to Agents with an upgrade test. Done: no `NotImplemented`/no-op reachable from a route; upgrade from the last commit passes.

**P1: Identity for background work (lead on Data, Codex on Agents).** Service principal per automation (Data's `sp:` principals and `lsp_` tokens exist); grants through
Data's iam; Agents mints/exchanges for it; chat bridge acts for the asking person where it can. Tests: a schedule runs with only its grants; bob/other workspace 404.

**P2: Real triggers and events (Codex on Agents; lead on Data's feed).** Executor for cron, interval and webhook; a Data **event feed** (file arrived, table changed, job or pipeline
finished or failed, alert fired) that Agents subscribes to as the principal; idempotency keys, loop protection (depth and rate), spend cap per automation, audit "started by
subscription X". Remove `condition` triggers or implement them over the feed. Pipeline `agent` step in Data (Airflow).

**P3: Governance and registry (lead, Codex).** Registry fields and states with draft/published versions (a published version is immutable, like skills); per-agent limits
(max steps, budget, tool risk cap); **tenant audit API** (queryable, exportable); admin view; erase covers all data.

**P4: Traces and evaluation (lead; as the earlier Phases 3-4).** OpenTelemetry GenAI spans (pinned version) to Data's collector into one MLflow experiment per agent, content only if
the experiment keeps it; thumbs and comments become assessments; evaluation datasets and judges run as the person or the automation, through the gateway (budgets); scheduled quality
checks as a Data job; judges on a sample of live traffic (rule of thumb 10-20%, tune). Human review queue only after a spike shows nothing runs on MLflow's server.

**P5: Console, Agents and Automations (Antigravity; console only, parallel with P0-P1).** Update `tasks/ag-agent-builder.md`: union with the shared kit, **Agents** tab (general
builder from the checklist) and **Automations** tab (When/Do over what P2 supports; shows what each needs, never fakes). Step 0 comparison note first, approved by the lead.

**P6: Safety hardening (lead).** Map each OWASP agentic risk to a test or control (tool misuse, identity, memory poisoning, supply chain, cascading failures): injection classifier
beside the regexes, tool-output isolation, memory writes audited, per-tool egress allow-list, skills pinned by digest (done) and only from granted registries.

**P7: Interop and scale (later).** Published agents expose an **A2A agent card and task endpoint** (read-only discovery first); check Data's MCP door against MCP 2026-07-28 (stateless,
enterprise-managed authorization) and MCP Apps; supervisor agent with on-behalf-of for multi-agent work; load and restore drills with agents in the mix.

## Order and gates
P0 → P1 → P2 in sequence (each unblocks the next); P3 and P4 after P1; P5 runs beside P0-P2; P6 continuously; P7 last. Per item: focused tests (SQLite and Postgres for Data; `make check`
for Agents), `scripts/full-check.sh --quick` after `git merge main`, `scripts/e2e-run.sh` after merges. The lead reviews each branch against git, not the report, and checks every new
door for "what can a valid token with bad intent reach?". Pushes only by the owner; `loamz-agents-ui` needs a first tag (owner) before apps depend on it.

## Verification (end to end)
`scripts/agents-smoke.py` on its own servers (Data, MLflow, Agents, a tiny model server in the script only): ana creates an agent and an automation (schedule, then a Data event);
the run starts under the automation's principal, calls Data MCP, the call shows in gateway usage and in one MLflow trace with versions; an eval run appears; the audit API lists
each step; bob gets 404 for all of it; budget exhaustion and loop protection stop a chain; a resumed run after a server restart keeps or refuses its identity. Browser step in the
e2e for create, automation, approval and Try-it. Upgrade drill from the previous commit for both repos.

## Needs the owner
Push of `loamz-data`, `loamz-agents` and `loamz-deploy` (and a first tag on `loamz-agents-ui`); confirm Agents may be given a migrations framework (a rule change: it said "no
backward compatibility"; enterprises need an upgrade path); the real model provider key for the end-to-end run.
