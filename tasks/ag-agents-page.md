# Agents page (branch task/ag-agents-page)

Track: **T-AI** (work item; suggested hands: Antigravity). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
The console shows the Loamz Agents connected to this workspace: which agents there are, what Data tools they use, their triggers and runs, with links to traces.

## Read first
`docs/proposals/0016-agents-and-triggers.md` (Console section), `web/src/agents.ts`, `web/src/components/Ask.tsx`, `../loamz-agents/specs/agents/v1/openapi.json` (paths `/api/v1/agents`, `/api/v1/triggers/*`, `/api/v1/threads/{id}/runs`).

## You own
`web/src/screens/agents/`, `web/src/components/agents/`, `web/src/mocks/agents.ts`. Sidebar AI/ML gets **Agents**. Never import Agents code; only its HTTP API through `web/src/agents.ts`.

## Rules for this kind of task
Console only. Use the design system (`web/src/design/`, never edit it; rules in `web/src/design/DESIGN.md`): orange = action, violet = selected, icons one size, calm screens.
Every screen has a loading, empty, error and "you can't see this" (404) state, works in light and dark and at phone width. Names, never ids. Build against the shapes in the proposal with a
small mock layer (`web/src/mocks/<area>.ts`, switched on by `?mock=1`) so you do not wait for the server; switch to the real routes when they answer.
Add your sidebar item, route and api functions near the end of `WorkspaceShell.tsx`, `route.ts`, `api.ts`; add a step to `web/e2e/workflow.spec.mjs` when the server side is live.

## Deliverables (one `- [ ]` each in `notes/ag-agents-page-todo.md`)
1. Not connected state (no `VITE_AGENTS_URL`): a plain explanation and what to set. Connected: a list of agents with name, description, tool count, last run.
2. Tabs **Agents**, **Tools** (the caller's EXECUTE functions with their input schema, and the Data MCP server address with a copy button and a short how-to for Claude/Cursor/Agents), **Triggers** (read-only list of cron, webhook and condition triggers with Run now), **Runs** (recent agent runs: agent, trigger, state, duration, link to the MLflow trace).
3. A page of one agent: tools it may call, recent runs, "Chat in Loamz Chat" link.

## Out of scope
Anything that runs agents, the Agents server.

## Done when
Works against the Agents dev server and degrades cleanly without it.
- `notes/ag-agents-page-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
