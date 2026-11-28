# ag-agents-registries Handoff

## Summary
- **Skills (`Kind::Skill`)**: Added `Kind::Skill` (`"skill"`) and `Privilege::CreateSkill` (`"CREATE_SKILL"`). Implemented MLflow 3.18 `/api/3.0/mlflow/skills` gateway routes (`create`, `bulk-register`, `search`, `get`, `update`, `delete`, JSON & multipart `versions`, `aliases`, `tags`), skill artifact authorization/proxying in `artifacts.rs`, `"skill"` role sync in `native.rs`, `Drop`/`Erase` cleanup, and read allowlist in `ui.rs`.
  - Written skill versions are immutable: `SkillVersionUpdate` (`PATCH .../versions/{ver}`) is removed (404), and `SkillVersionDelete` requires `Privilege::Manage` and writes an audit row.
  - Every mutating skill operation records an audit row (`mlflow.skill.*`).
- **MCP servers (`Kind::McpServer`)**: Added `Kind::McpServer` (`"mcp_server"`) and `Privilege::CreateMcpServer` (`"CREATE_MCP_SERVER"`). Implemented MLflow 3.18 `/api/3.0/mlflow/mcp-servers` gateway routes (`create`, `search`, `get`, `update`, `delete`, `versions` including atomic create on `register_mcp_server`, `endpoints`, `aliases`, `tags`), refusing server-side URL fetching (`register-from-url`, `discover`, `refresh`) and rejecting credentials.
  - Written MCP server versions are immutable: `McpServerVersionUpdate` (`PATCH .../versions/{ver}`) is removed (404), and `McpServerVersionDelete` requires `Privilege::Manage` and writes an audit row.
  - Every mutating MCP server operation records an audit row (`mlflow.mcp_server.*`).
- **MLflow 3.18 Schema Findings (`mcp_server_api.py` & `skill_registry_api.py`)**:
  - `skill_registry_api.py` uses `extra="forbid"` on all request models (`CreateSkillRequest`, `UpdateSkillRequest`, `CreateSkillVersionRequest`, `BulkRegisterSkillsRequest`, `SetSkillAliasRequest`, `SetTagRequest`). Gateway enforces exact field allowlists and runs credential key checks on all skill payloads.
  - `mcp_server_api.py` uses `CreateMCPServerRequest` (`name`, `description`, `icons`), `UpdateMCPServerRequest` (`display_name`, `description`, `icons`), `CreateMCPServerVersionRequest` (`server_json`, `status`, `source`, `tools`, `connect_options`), `CreateMCPAccessEndpointRequest`/`UpdateMCPAccessEndpointRequest` (`server_version`, `server_alias`, `url`, `transport_type`), `SetAliasRequest` (`alias`, `version`), `SetTagRequest` (`key`, `value`). Inside `CreateMCPServerVersionRequest`, `ServerJSONPayload` has `extra="allow"` (`packages[].transport`, `packages[].environmentVariables[].isSecret`, `remotes[].url`, `repository`, `_meta`) and unwraps a `server_json.server` envelope. Gateway enforces strict field allowlists across all request models, `ServerJSONPayload`, `packages`, `environmentVariables` (`isSecret` must be boolean), `remotes` (`type`, `url` only), `repository`, `tools`, and `connect_options` (`hidden` only), rejects `server_json.server` envelopes, and rejects credential-bearing keys and server-side fetch flags.
- **Data MCP server**: `/api/v1/workspaces/{ws}/mcp` appears automatically as `loamz.data/mcp` in each workspace's MCP server registry (`search`, `get`, `versions`, `endpoints`) and refuses modification/deletion.
- **UI**: `door.rs` `NOT_YET` does not hide `#/skills` or `#/mcp-registry`; added "Open MCP registry" and "Open Skills registry" buttons in `web/src/screens/agents/Agents.tsx` Tools tab.

## Verification
- `tests/it/mlflow_registries.rs`: `4 passed; 0 failed` (SQLite + Postgres), covering all skill & MCP server routes, `404` on `PATCH` versions, unknown-field & `server_json.server` envelope rejections (`400`), audit row assertions, delegated agent narrowing, job token (`Scope`) narrowing, and built-in Data MCP server.
- `scripts/mlflow-registries-smoke.sh`: real MLflow 3.18 client (`register_skill`, `pull_skill_version`, `register_mcp_server`, `search_mcp_servers`, `bob` isolation) + framed MLflow UI door checks (`#/skills`, `#/mcp-registry`, `ajax-api/3.0/mlflow/skills`, `ajax-api/3.0/mlflow/mcp-servers`).
- `scripts/full-check.sh --quick` on `task/ag-agents-registries` (after merging `main`).

## What Was Not Checked
- Full visual Playwright browser click-through of the framed MLflow UI `#/skills` and `#/mcp-registry` React views (verified via HTTP/cookie door exchange and `ajax-api/3.0/mlflow/{skills,mcp-servers}` in `scripts/mlflow-registries-smoke.sh`).
- End-to-end execution of `TaskKind::Drop` / `TaskKind::Erase` durable tasks specifically for `Kind::Skill` and `Kind::McpServer` (direct gateway `DELETE` is tested in `mlflow_registries.rs`).
