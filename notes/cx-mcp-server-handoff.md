# Handoff for the Data MCP server

- MCP uses the official [Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) at `/api/v1/workspaces/{ws}/mcp`. Send a Loamz bearer token on every request. Viewers and analysts cannot open the route. Legacy Streamable HTTP sessions are tied to the workspace, person and client or agent pair, with a five-minute SDK idle limit.
- Set `LOAMZ_DATA_MCP_HOSTS` to the comma-separated hostnames or authorities served by the deployment. The default is loopback. Browser Origin requests are refused. POST uses the SDK's Streamable HTTP responses, including SSE for legacy sessions. Standalone GET streams are disabled. Sessions are local to the server process.
- The tools call the normal functions, SQL, catalog, knowledge and pipeline services. SQL accepts one guarded query and returns at most 200 rows. Functions use the caller's current rights. A run still pending after 25 seconds returns its ID and state for the regular run API.
- Tool calls create a metadata-only audit entry and tracing span sharing a call ID. The input and output limits are 64 KiB and 256 KiB. The HTTP body limit is 128 KiB. The production logger drops SDK events because debug logging there can contain tool arguments and results.
- Focused tests use the real SDK and router with SQLite and PostgreSQL. The test agent leases and completes compute runs through the real agent routes. The tests did not run a worker sandbox, execute a live Airflow DAG, search a populated external index, or use a third-party MCP client. External connectors and the console were outside the brief. No external trace exporter was added.

## WIRE

- `server/server/Cargo.toml` and `Cargo.lock` add `rmcp`. `ai/mod.rs` and `lib.rs` register the edge.
- `compute/pipelines/overview.rs` shares the existing pipeline trigger between REST and MCP. `main.rs` filters SDK logging.
- OpenAPI documents the route. `tests/it/main.rs` registers the client tests. `tests/layering.rs` places MCP above compute. No migration.
