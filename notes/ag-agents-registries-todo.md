# ag-agents-registries — Done

- [x] Step 1: Skills (`Kind::Skill`, `Privilege::CreateSkill`, MLflow `api/3.0/mlflow/skills` gateway routes, `native.rs` `"skill"` role sync, `Drop`/`Erase`, `ui.rs` `READS`, `artifacts.rs` skill artifact proxying)
- [x] Step 2: MCP servers (`Kind::McpServer`, `Privilege::CreateMcpServer`, MLflow `api/3.0/mlflow/mcp-servers` gateway routes, `native.rs` `"mcp_server"` role sync, `Drop`/`Erase`, `ui.rs` `READS`, credential & server-side URL fetch refusal)
- [x] Step 3: Built-in workspace Data MCP server (`/api/v1/workspaces/{ws}/mcp` exposed as `loamz.data/mcp` in search, get, versions, endpoints)
- [x] Step 4: Linked Skills and MCP registries from `web/src/screens/agents/Agents.tsx` Tools tab (tabs already unhidden in `door.rs`)
- [x] Step 5: Added `server/server/tests/it/mlflow_registries.rs` (SQLite + Postgres) and `scripts/mlflow-registries-smoke.{sh,py}` against isolated server + real MLflow 3.18
- [x] Merged `main` and verified `scripts/full-check.sh --quick` (`7b2dc5be`)
