# Agents use Data's model gateway and MCP tools (repo `../loamz-agents`, branch task/gateway-mcp)

Existing worktree `../loamz-agents-gateway-mcp` (branch already made from main, no work in it). Read that repo's `CLAUDE.md`. Data (`../loamz-data`) is
read-only for you.

## Do
1. **Models through Data's gateway.** Data serves `/api/v1/workspaces/{ws}/gateway/v1/{chat/completions,embeddings,models}`
   (`loamz-data/server/server/src/ai/gateway/door.rs`: chat-completions shape, `model` = endpoint name, the person's bearer token, budgets, usage).
   Agents' `openai/` provider uses the Responses API and compatible providers never get a base URL (`runtime/providers/llm/factory.py`). Add a
   `loamz-data/<endpoint>` provider using chat completions against the chat's Data workspace (an agent has `data_workspace`), with a token exchanged
   per request for audience `loamz-data` (`runtime/auth/brokers.py`, `DATA__*` settings). Streaming and tool calls work. Work with no person token
   (background) is refused clearly. Never log tokens or prompts. The model list offers the person's endpoints.
2. **Data's MCP server** as the person: streamable HTTP at `/api/v1/workspaces/{ws}/mcp` (`loamz-data/server/server/src/ai/mcp/`; no Origin header,
   sessions bound to identity). Tool names with dots (`catalog.schema.fn`) must be mapped to safe names and back. Attach only with a Data workspace;
   respect the agent's tool choices; `run_pipeline` and anything that writes needs approval.
3. **Proof:** `scripts/data_integration_smoke.py` against real processes you start on free ports (Data built from `loamz-data` main with a fresh
   database as its `scripts/e2e-run.sh` does; Agents; a tiny OpenAI-compatible model server in the script only; the shared dev containers): a person
   registers a gateway endpoint, chats with an agent of the workspace, Data's usage shows the call, a Data MCP tool is called, another person gets
   nothing. Report the env vars to start Agents beside Data's dev stack.

## Done means
ruff clean, `pytest -n 4 server/agents/tests` and touched runtime tests pass, `make spec` if routes change. Commit, no trailers; do not merge or push;
do not touch the dev stack on 8020/5180/8097/5100/8095. Report what you could not run.
