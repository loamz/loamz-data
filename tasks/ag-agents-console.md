# The Agents page, working against a real Agents server (branch task/ag-agents-console)

Read `tasks/README.md`, `AGENTS.md` (no stand-ins), `web/src/design/DESIGN.md`. Worktree `../loamz-data-ag-agents-console`. Console and its docs only
(`web/`, `docs-site/`); never edit `web/src/design/`, `server/`, or `../loamz-agents` (read it only). Another builder is working in
`../loamz-agents-gateway-mcp` and `../loamz-data-lead-features` (the Features page): stay out of both. Test rule: 2 minutes.

## What is true now
- `../loamz-agents` main: an agent has `data_workspace`; `GET /api/v1/agents?data_workspace=<ws>`; `POST /api/v1/agents` (name, role, instructions,
  model, data_workspace); `POST /api/v1/threads` `{agent_id}` opens that agent's conversation; a message into a thread is `POST /api/v1/chat`.
- The console's browser token is accepted by Agents. Client code: `web/src/agents.ts`; screen: `web/src/screens/agents/Agents.tsx`.
- The page was never run against a real server.

## Run it for real
Start the Agents server on port 8000 from `../loamz-agents` (SQLite is the default; Redis optional):
`LOAMZ_AGENTS_OIDC__ISSUER=http://127.0.0.1:8082/realms/loamz LOAMZ_AGENTS_OIDC__INSECURE_HTTP=true uv run --package loamz-agents-server loamz-agents-server serve --port 8000`
plus its `DATA__*` settings (`bootstrap/container.py`; the client secret file is `loamz-data/.dev/agents-client-secret`; never print it). Then you may
restart the dev stack once (stop `scripts/dev.sh`'s process group, start it again): it wires `/agents` when port 8000 answers. Say you did.
No model key on this machine: chatting may be refused by the server; show that refusal as it comes, never fake a reply.

## Do
1. **Agents tab:** this workspace's agents (name, role, model, last active), Create (name, role, instructions, model; sends `data_workspace`), Edit,
   Delete with the confirm. Empty state with Create.
2. **One agent:** its definition and a conversation, reusing the existing chat components (`components/Ask.tsx`, `Thread`): one set of chat code for
   every chat, no second copy. The thread is the agent's (`POST /threads {agent_id}`).
3. **Tools tab:** only the workspace's Data MCP address (copy button) and the functions the person may call. **Remove the Triggers tab** (Agents cannot
   list them safely yet). Runs tab stays, and says traces come later.
4. Not connected, not answering, refused: plain messages, no endless "Loading…".
5. Docs: the Agents page in `docs-site`.

## Done means
`pnpm exec tsc --noEmit` and `pnpm test` pass; a table in `notes/ag-agents-console-handoff.md` of each action and its result as ana, and what bob sees,
on the running site, with what you could not check (and any refusal text from the Agents server). Commit on your branch, short subjects, no trailers;
do not merge or push. No screenshots in git.
