Owner: Antigravity (console only; `web/` and `docs-site/`; start after `ag-agents-read-registries` is handed off, so the Agents repo has one writer)

# The agent builder: from a four-field modal to a real one (branch task/ag-agent-builder)

Read `tasks/README.md`, `web/src/design/DESIGN.md` (never edit `web/src/design/`), `AGENTS.md` (no stand-ins). Worktree `../loamz-data-ag-agent-builder`.
Console only. A thing that needs a change in `../loamz-agents` or in Data's server is **listed in the handoff, not built here**.

## Why the first version was naive
It was specified as the four fields of the API (name, role, instructions, model) in a modal, and nobody compared it with how people build agents today.
But the Agents server already has far more than the form uses (`features/directory/agents/api.py`): `POST /agents/draft` (an agent from a sentence),
`abilities` (skills, built-in tools, apps), `tool_access` (per tool group: allow or ask), `look` and avatar upload, templates (`/marketplace`), pin, contacts,
`GET /agents/tools`, `GET /agents/looks`. And Data has what a model field should list: the workspace's gateway endpoints (`/gateway/v1/models`).

## Step 0 (before any code): compare, then a one-page layout
Open and screenshot-compare (in `notes/ag-agent-builder-design.md`, no screenshots in git, describe in words): Databricks Agent Bricks and AI Playground, OpenAI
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
