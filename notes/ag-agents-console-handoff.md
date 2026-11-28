# Handoff: The Agents page against a real Agents server (`task/ag-agents-console`)

## What Changed
1. **Agents Client (`web/src/agents.ts`)**:
   - Extended `Agent` (`instructions`, `model`, `data_workspace`, `allowed_tools`, `last_active`, `last_message`, `thread_id`) and added `AgentIn` and `AgentPatch` matching `../loamz-agents`.
   - Added `createAgent` (`POST /api/v1/agents`), `updateAgent` (`PATCH /api/v1/agents/{id}`), and `deleteAgent` (`DELETE /api/v1/agents/{id}`).
   - Updated `newThread(base, agentId?)` to send `{ agent_id }` when opening an agent's conversation.
   - Updated `AgentsError` to surface problem-JSON `detail`/`title` from server refusals and added an 8s timeout so offline/unreachable states fail cleanly.
   - Removed the unused `AgentTrigger` type.
2. **Shared Chat Component (`web/src/components/Ask.tsx`)**:
   - Added optional `agentId` and `initialThreadId` props so the agent detail page reuses `Ask` and `Thread` directly (no duplicate chat code).
3. **Agents Screen (`web/src/screens/agents/Agents.tsx`)**:
   - **Agents tab**: lists workspace-scoped agents (`name`, `role`, `model`, `last_active`), empty state with **Create agent**, **Create** dialog (sending `data_workspace`), **Edit** dialog, and **Delete** with `confirmAction`.
   - **One agent**: displays definition (`role`, `model`, `instructions`), embeds `<Ask>` with `agentId` and `initialThreadId`, and shows recent runs (`Traces come later`).
   - **Tools tab**: displays the workspace Data MCP address with **Copy address** and callable functions (`api.functionTools(ws)`).
   - **Triggers tab**: removed.
   - **Runs tab**: kept, with `Traces come later`.
4. **Documentation (`docs-site/docs/console/agents.md`, `docs-site/mkdocs.yml`)**:
   - Added the Console Agents page documentation and linked it in `mkdocs.yml`.

## Live Verification (`ana` and `bob`)
Tested with Playwright against `loamz-agents-server` on `http://127.0.0.1:8000` (OIDC `http://127.0.0.1:8082/realms/loamz`, `LOAMZ_AGENTS_DATA__URL=http://127.0.0.1:8020`) and `loamz-data` on `http://127.0.0.1:8020`, proxied through Vite with `VITE_AGENTS_URL=/agents`.

| Role | Action | Result | Notes |
|---|---|---|---|
| `ana` | Open Agents page (no Triggers tab) | Pass | Rendered Agents, Tools, Runs tabs |
| `ana` | Create agent (`POST /api/v1/agents`) | Pass | Created `Sales Analyst` with `data_workspace` |
| `ana` | Edit agent (`PATCH /api/v1/agents/{id}`) | Pass | Updated role to `Updated SQL analyst` |
| `ana` | One agent + chat (`POST /threads {agent_id}`, `POST /chat`) | Pass | Real 503 refusal shown in `Thread`: `"No AI model is connected to this server yet, so agents cannot answer. The person who runs the server needs to add a model key."` |
| `ana` | Tools tab (MCP URL + functions) | Pass | Workspace MCP address, Copy button, and Callable functions rendered |
| `ana` | Runs tab | Pass | Shows Runs tab with `Traces come later` |
| `ana` | Delete agent (`DELETE /api/v1/agents/{id}`) | Pass | Deleted `Sales Analyst` after confirmation |
| `bob` | Open Agents & Tools tabs | Pass | Sees empty workspace agents list, no Triggers tab, workspace MCP URL & callable functions |

## What Was Checked & What Could Not Be Checked
- **Checked**:
  - `cd web && timeout 120 pnpm exec tsc --noEmit && timeout 120 pnpm test` (`12 passed (12)`, `140 passed (140)`).
  - Live Playwright CRUD, chat refusal rendering, Tools tab, Runs tab, and `bob` workspace view against `loamz-agents-server` + `loamz-data`.
- **Not checked**:
  - Successful streaming LLM reply in agent chat (blocked by no model key on this machine; real `503` refusal from `loamz-agents-server` verified above).
  - `scripts/dev.sh` restart (dev server on 8020/5180 was left running untouched; verification ran against an isolated Vite instance proxying `/agents` to port 8000 and `/api` to port 8020).
