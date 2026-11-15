# Track T-AI: AI and Agents

Start with one line: `Do tasks/track-ai.md.` You are the developer of this whole area: server, console, doors and runner pieces it needs, SDK, deploy, docs. Standing rules: `tasks/README.md`, `docs/process/parallel-work.md`, `docs/process/integrating-a-tool.md`, `docs/product/tracks.md`.

## Reference implementations (read before you write)
Read `docs/process/reference-implementations.md`: it says which file to copy for each step. For this track: MLflow section (identity header, grants synced from the catalog, the door and ticket/cookie) and Pipelines section for the definition and `Operator` key; gateway spike: `scripts/gateway-spike.sh`.

## Mission
People call models, chat in a Playground, and Loamz Agents works with Data as the person: tools, triggers, pipelines, traces.

## Contracts (final; change them by committing to the proposal first)
0015 (AI gateway), 0016 (agents and triggers)

## You own
server `ai/gateway/` (all of it: door, endpoints, secrets, usage, budgets), `ai/mcp/`, the `agent` pipeline step in `compute/pipelines/` (after `T-DATA`'s `check` step lands, coordinate), settings for the gateway; console `web/src/screens/gateway/`, `screens/agents/`, `components/gateway/`, `components/agents/`; SDK `sdk/src/loamz/ai.py`; deploy role changes for the OpenBao passphrase.

## Work items, in order
Each item that names a brief (`tasks/<name>.md`) is that brief; do not wait for another track, build to the contract with fakes and mocks.
1. Gateway door and MLflow sync first (the contract is final): `gateway/v1/*` routes, endpoints, secrets (write-only), access sync to MLflow roles by endpoint id, workspace budget write by the service, KEK from OpenBao with a refusal to run native gateway on the default passphrase. Security-sensitive: the lead reviews the door before merge.
2. `cx-gateway-usage-budgets` (usage rollups, person and endpoint budgets, traces list).
3. `ag-gateway-pages` (Playground, AI Gateway admin pages).
4. `cx-mcp-server` (governed MCP at `/workspaces/{ws}/mcp`).
5. `ag-agents-page` and the Agents seams of 0016: the `agent` step (Data calls Agents with the service client and `X-Loamz-On-Behalf-Of`), Agents starting pipelines, traces and evals to MLflow, with the Agents repo side agreed in a short note in `../loamz-agents`.

## Interfaces
- You need: `T-DATA` for `POST /pipelines/{id}/runs` (so Agents can start pipelines) and the `check`-step edits to the same pipeline files; `T-KNOW` for the `knowledge_search` MCP tool.
- You give: `/gateway/v1/embeddings` to `T-KNOW` (the embedding calls), `/gateway` chat to everything else.

## Working rhythm
One worktree and branch per work item (`task/<name>`), keep `notes/<name>-todo.md`, hand-off `notes/<name>-handoff.md` at the end of each item. Security-sensitive items are marked: ask the lead to review before merge, do not wait idle (start the next item).
When your branch is ready the lead integrates it with `scripts/integrate.sh task/<name>`.

## Track done when
Every work item is integrated, the track's browser step is in `web/e2e/workflow.spec.mjs`, its docs-site page and platform-map row say "built", and a short `notes/track-ai-report.md` lists what is not done and why.
