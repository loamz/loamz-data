# ag-agents-registries Handoff

## Summary
- **Skills (`Kind::Skill`)**: Added `Kind::Skill` (`"skill"`) and `Privilege::CreateSkill` (`"CREATE_SKILL"`). Implemented MLflow 3.18 `/api/3.0/mlflow/skills` gateway routes (`create`, `bulk-register`, `search`, `get`, `update`, `delete`, versions JSON + multipart, aliases, tags) in `server/server/src/ai/mlflow/skills.rs`, skill artifact authorization/proxying in `artifacts.rs`, `"skill"` role sync in `native.rs`, `Drop`/`Erase` cleanup in `lifecycle/service.rs` and `mlflow/service.rs`, and read allowlist in `ui.rs`.
- **MCP servers (`Kind::McpServer`)**: Added `Kind::McpServer` (`"mcp_server"`) and `Privilege::CreateMcpServer` (`"CREATE_MCP_SERVER"`). Implemented MLflow 3.18 `/api/3.0/mlflow/mcp-servers` gateway routes (`create`, `search`, `get`, `update`, `delete`, versions including atomic create on `register_mcp_server`, access endpoints, aliases, tags) in `server/server/src/ai/mlflow/mcp_servers.rs`. Refuses server-side URL fetching (`register-from-url`, `discover`, `refresh`, `register_from_url`/`discover_tools`/`refresh_tools`/`fetch` flags) and never stores credentials (`headers`, `token`, `password`, `authorization`, `api_key`, `secret`, `credentials`, `bearer`).
- **Data MCP server**: `/api/v1/workspaces/{ws}/mcp` appears automatically as `loamz.data/mcp` in each workspace's MCP server registry (`search`, `get`, `versions`, `endpoints`) and refuses modification/deletion.
- **UI**: `door.rs` `NOT_YET` does not hide `#/skills` or `#/mcp-registry`; added "Open MCP registry" and "Open Skills registry" buttons in `web/src/screens/agents/Agents.tsx` Tools tab.

## Verification
- `scripts/mlflow-registries-smoke.sh` against an isolated server + real MLflow 3.18 (`7b2dc5be` / pre-merge `mcp_servers.rs` fix):
  - `PASS  ana registers skill`
  - `PASS  ana pulls skill`
  - `PASS  ana registers MCP server`
  - `PASS  Data MCP server appears in registry`
  - `PASS  bob does not see skill before grant`
  - `PASS  bob does not see MCP server before grant`
- `scripts/full-check.sh --quick` on `task/ag-agents-registries` (`7b2dc5be`, after merging `main`):
  - `fmt`: exit 0 (1s)
  - `clippy`: exit 0 (32s)
  - `services`: exit 0 (0s)
  - `test-clean`: exit 0 (0s)
  - `build-tests`: exit 0 (88s)
  - `test-sqlite`: exit 0 (106s) — 479 passed, 0 failed, 237 ignored
  - `test-postgres`: exit 0 (53s) — 220 passed, 0 failed, 0 ignored
  - `web`: exit 0 (13s)
  - `result: PASS`

## What Was Not Checked
- Live browser click-through of the framed MLflow UI Skills (`#/skills`) and MCP (`#/mcp-registry`) tabs and the Agents page Tools tab links on port 5180.
- End-to-end execution of `TaskKind::Drop` / `TaskKind::Erase` durable tasks specifically for `Kind::Skill` and `Kind::McpServer` (code paths wired in `lifecycle/service.rs` and `mlflow/service.rs`, direct gateway `DELETE` tested in `mlflow_registries.rs`).
- Direct job token (`Scope`) test case on `Kind::Skill` / `Kind::McpServer` in `mlflow_registries.rs` (delegated agent narrowing tested in `skills_routes_authz_and_narrowing`).
