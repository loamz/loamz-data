# Todo: Agents page against real Agents server

- [x] Read `web/src/agents.ts`, `web/src/screens/agents/Agents.tsx`, `web/src/components/Ask.tsx`, and `../loamz-agents` API contracts
- [x] Start real `loamz-agents-server` on port 8000 (SQLite + OIDC + DATA__* settings, never printing secrets) and verify `/agents` wiring
- [x] Fix `web/src/agents.ts` and `web/src/screens/agents/Agents.tsx` for Agents tab (workspace filter `data_workspace`, Create/Edit/Delete, empty state), One agent view (definition + conversation reusing `Ask.tsx`/`Thread` with `POST /threads {agent_id}`), Tools tab (workspace Data MCP address + copy + callable functions), remove Triggers tab, keep Runs tab, plain error/refusal/offline states
- [x] Update Agents docs in `docs-site/`
- [x] Verify with Playwright as `ana` and `bob` against the real `loamz-agents-server` + `loamz-data`, record table in `notes/ag-agents-console-handoff.md`
- [x] Run `pnpm exec tsc --noEmit` and `pnpm test`, commit on `task/ag-agents-console` (no trailers, no screenshots, do not push/merge)
