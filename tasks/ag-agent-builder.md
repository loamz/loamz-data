Owner: Antigravity (this is P5 of `docs/product/agents-enterprise-plan.md`: the Agents section is **two tabs, Agents and Automations**; an Automation is When (schedule, webhook, Data event, another agent) then Do (run an agent, run a pipeline, call a function); Chat's personal-agent builder is reused for the Agents tab through the shared kit `../loamz-agents-ui`, not rebuilt, and not copied whole; console only; `web/` and `docs-site/`; start after `ag-agents-read-registries` is handed off, so the Agents repo has one writer)

# The agent builder: from a four-field modal to a real one (branch task/ag-agent-builder)

Read `tasks/README.md`, `web/src/design/DESIGN.md` (never edit `web/src/design/`), `AGENTS.md` (no stand-ins). Worktree `../loamz-data-ag-agent-builder`.
Console only. A thing that needs a change in `../loamz-agents` or in Data's server is **listed in the handoff, not built here**.

## Why the first version was naive
It was specified as the four fields of the API (name, role, instructions, model) in a modal, and nobody compared it with how people build agents today.
But the Agents server already has far more than the form uses (`features/directory/agents/api.py`): `POST /agents/draft` (an agent from a sentence),
`abilities` (skills, built-in tools, apps), `tool_access` (per tool group: allow or ask), `look` and avatar upload, templates (`/marketplace`), pin, contacts,
`GET /agents/tools`, `GET /agents/looks`. And Data has what a model field should list: the workspace's gateway endpoints (`/gateway/v1/models`).

## The owner's own reference: `~/personal/raavan-builder` (read it first; it is better than ours)
Next.js and React Flow, old, but it gets the idea right: **an agent is a visible composition of parts, each with its own settings**, not a form.
- Landing with **templates** (Simple assistant, Research agent with a safety guardrail and web search, Customer service that classifies then routes, Data enrichment, Planning helper).
- A **palette** by group (Core: Start, Agent, Classify, End; Action: Tool, Guardrail, Skill, MCP server; Logic: If/else, While; Review: User approval; State: Memory; Note).
- A **canvas** where you see what the agent is made of and how it flows; click a part and a right-hand **inspector** opens with that part's real knobs
  (`src/components/PropertyPanel.tsx`): Agent: instructions, include chat history, model, output format, temperature, max tokens, top p, show in chat, continue on error,
  max iterations. Tool: which tool, **HITL mode**. MCP: server, transport, URL, **tool filter** (enabled tools). Skill. Guardrail: input/output mode, checks, custom prompt.
  Memory: backend, session TTL, max messages. Approval gate. Router: routing key and routes.
- **Run chat inside the builder** with sessions, streaming events, and **tool results that open mini-apps** in a side panel (`BuilderChat.tsx`, `PipelineAppPanel.tsx`).
- Draft badge, rename, copy as JSON, delete; light and dark.

**What this means for us.** Adopt the idea, not the code: our console is Vite with the shared design system and chat components. **We do not build a flow
engine** (If/else, While, Classify nodes). An agent already chooses its path itself, and Data's pipelines (Airflow) are the fixed-flow engine. What we need
instead is **events**: an agent *subscribes* to things that happen and does its work. So the builder has a composition view (the agent in the middle, its parts
attached: Model, Instructions, Tools, Skills, MCP servers, Knowledge, Memory, Guardrails, Approvals, each opening an inspector with the knobs the Agents
server really accepts) **and a "When" part**: what wakes the agent. Any "flow" picture is a read-only view derived from subscriptions (this event, then
this agent, then what it published), never a thing the server executes. Never draw what the server cannot do.

**"When" (subscriptions), what exists and what does not.** Agents has schedule, interval and webhook triggers (webhook secret verified, shown once); a
"condition" trigger exists with no executor. Data has events worth subscribing to but no agent-facing feed yet: a file arrived in a volume, a table changed, a
job or pipeline finished or failed, an alert fired. Design in the layout note what the person picks ("When: a schedule / a webhook / a file arrives / a table
changes / a pipeline fails / another agent says"), build the picking and showing in the console, and **list in the handoff what each needs** from Agents and
Data. Known costs to state, not ignore: background runs have no person's token, so they need a service principal (Agents plan phase 5); chains of agents need
loop protection and a spend cap; every event-started run is audited and named as started by that subscription.

## Step 0 (before any code): compare, then a one-page layout
Open raavan-builder first, then screenshot-compare (in `notes/ag-agent-builder-design.md`, no screenshots in git, describe in words): Databricks Agent Bricks and AI Playground, OpenAI
GPT/Agent builder, Claude Projects, Microsoft Copilot Studio, Dify. List what each does that matters, then choose. Keep it calm: not every option on screen
(`docs/…/ui-restraint`: compare first, don't stack controls). The lead approves the layout note before step 2.

## The checklist (each box is a visible, working thing; none mocked)
### Create
- [ ] **Start from:** "Describe it" (one sentence, calls `POST /agents/draft`, shows what it made, the person edits then creates; shows `missing`), "From a template" (marketplace), "Blank".
- [ ] A **page**, not a modal: a left column of settings, a right **live test chat** (the shared chat components, `components/Ask.tsx`, one chat code) that talks to the draft before it is saved.
- [ ] Name, one-line job, **avatar and look** (`/agents/looks`, upload).
### Instructions
- [ ] A real instructions editor (roomy, monospace-free, character count against the 8000 limit), with "improve this" only if the Agents server offers it (else list it).
- [ ] Optionally take instructions from a **governed prompt** (`catalog.schema.name@alias`, picker over the workspace's prompts; needs an Agents change: list it).
### Model
- [ ] A **picker of the workspace's gateway endpoints** (name, provider/model, kind), not a free text box; shows budget left; "no endpoint yet" leads to AI Gateway. Saves the `loamz-data/<endpoint>` form the Agents provider reads.
### Tools and knowledge
- [ ] **Abilities** grouped as *Skills*, *Built-in tools*, *Apps* (from `GET /agents/tools`), searchable, each with a short plain description and a switch.
- [ ] **Data access:** this workspace's data (tables the person may see, functions, knowledge bases) as one "Workspace data" group, with the MCP address.
- [ ] Per tool group **Allow / Ask first / Block** (`tool_access`); anything that writes defaults to Ask. A clear sentence on what Ask means.
- [ ] **Governed skills and MCP servers** from the registries (after `ag-agents-read-registries` merges): pick `catalog.schema.name`, pin version or alias, show the pinned version.
- [ ] **Knowledge bases** of the workspace as a picker (`knowledge_search`); says which the person may not see (404 = absent, never a "forbidden" label).
### From raavan: knobs per part (only those the Agents server accepts; list the rest as gaps)
- [ ] Model parameters (temperature, max tokens, top p), max iterations, output format, include chat history.
- [ ] Tool filter per connected MCP server (which of its tools the agent may use), Allow / Ask / Block per tool (HITL).
- [ ] Guardrails on input and output (what is checked, what happens when it trips); Memory (backend, how long, how many messages); Approval gates.
- [ ] **When:** the subscription part (schedule, webhook today; Data events as the backend allows): shows what wakes the agent, last fired, a paused switch.
- [ ] Templates that fill the composition (Research agent, Data analyst on this workspace's tables, Customer service, Knowledge assistant).
- [ ] Sessions in the test chat (several test conversations kept while you edit), and a tool result that offers an app opens it beside the chat.
### Limits and safety
- [ ] Shown, not hidden: which workspace's data it can read (the one it is in), the budget it spends from, who can use it. Max steps / spend per chat only if the Agents server has it (else list).
### Sharing
- [ ] Who may use and who may edit (the workspace's members/groups), what the Agents API gives (list gaps).
### Test, then publish
- [ ] **Draft vs published:** edits do not change what others talk to until "Publish"; a version history with who and when (needs an Agents change if absent: list it).
- [ ] **Try it** panel: starter prompts, shows tool calls and the approval prompt as they happen; a "Runs" link to the trace once traces exist.
### The list page
- [ ] Cards or a table with avatar, name, job, model, tools count, last used; filter, search, **pin**; empty state offers the three starts; delete with confirm.
- [ ] A detail page per agent: Overview (the same editor), Chats (`/agents/{id}/view/chats`), Runs, Access.
### Quality of the whole
- [ ] Light and dark; no violet text (violet marks selection only); icons one size; works at 1280 wide and on a phone-width window.
- [ ] Refusal text from the Agents server shown as it comes; never a fake reply; no endless "Loading…".
- [ ] `web/e2e/workflow.spec.mjs` step: create from a sentence, change a tool to Ask, chat in the test pane (refusal acceptable when no model key), publish.
- [ ] `docs-site`: the agent builder page.

## Done means
`pnpm exec tsc --noEmit` and `pnpm test` pass; the e2e step passes with `scripts/e2e-run.sh`; handoff `notes/ag-agent-builder-handoff.md` with a table of each box
(done / needs Agents change / needs Data change) checked live as ana and bob. Short commit subjects, no trailers; do not merge or push.
