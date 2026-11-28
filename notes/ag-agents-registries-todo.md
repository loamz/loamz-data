# Todo: Agents' tools and skills from MLflow, governed

- [ ] Read MLflow 3.18 `mcp_server_api.py` & `skill_registry_api.py`, `mlflow/{model,registry,native,ui,door}.rs`, `authz.rs`, and `catalogs`
- [ ] Step 1: Add catalog kind `skill` + `CREATE_SKILL` privilege, routes/handlers in `mlflow/{model,registry,ui}.rs`, role sync in `native.rs`, drop/erase durable tasks, commit
- [ ] Step 2: Add catalog kind `mcp_server` + `CREATE_MCP_SERVER` (or `CREATE_SKILL`/`CREATE_MCP_SERVER`), routes/handlers in `mlflow/{model,registry,ui}.rs` with SSRF/fetch refusal & credential/header/token/password refusal, role sync in `native.rs`, drop/erase durable tasks, commit
- [ ] Step 3: Inject workspace Data MCP server (`/api/v1/workspaces/{ws}/mcp`) into each workspace's MCP server registry responses without registration, commit
- [ ] Step 4: Unhide Skills/MCP tabs in `mlflow/door.rs` (`NOT_YET`) and link from Agents page Tools tab (`web/src/screens/agents/Agents.tsx`), commit
- [ ] Step 5: Add focused SQLite + Postgres integration tests (every route, 404 without grant, job token & delegated agent narrowing), verify `isolation.rs` + `layering.rs`, write and run `scripts/mlflow-registries-smoke.py`, commit
- [ ] Merge `main`, run `scripts/full-check.sh --quick`, write `notes/ag-agents-registries-handoff.md` with smoke output + full-check report, commit
