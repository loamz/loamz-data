Owner: parked (was Antigravity; not started; the lead reassigns it after P1)

# Agents use the governed skills and MCP servers (repo `../loamz-agents`, branch task/ag-registries, new worktree `../loamz-agents-registries` from main)

Read `../loamz-agents/CLAUDE.md`, `tasks/README.md` here, `docs/design/mlflow-contract.md`, `notes/ag-agents-registries-handoff.md`. Phase 2, second half. Data
(`../loamz-data`) is read-only for you. Do not touch the dev stack (8020/5180/8097/5100/8095/8000): start your own Data, MLflow and Agents on free ports
(`../loamz-data/scripts/mlflow-registries-smoke.sh` shows how; `data_integration_smoke.py` in this repo shows Agents beside Data).

## Do (commit after each)
1. **Skills from the registry.** An agent of a Data workspace may name skills by `catalog.schema.name@alias` or `…:version`. Agents reads them from Data's gateway
   (`/api/v1/workspaces/{ws}/mlflow/…`, `api/3.0/mlflow/skills`, with the token exchanged per request for audience `loamz-data`, as the model provider does) **as the
   person**, so Data's grants decide. Pull the version's files into the existing `SKILL.md` loader. **Pin:** store the resolved version and its `digest` when the agent
   is saved; a moved alias or a changed digest is never silently followed (refuse and say so). A source of type `git` without a digest is refused. 404 means the person
   may not see it: the agent runs without that skill and says which one is missing. Never fetch a URL the registry returned without the digest check.
2. **Registered MCP servers as connectors.** An agent may attach a registered server (`catalog.schema.name`), read through the same door; only its **remote**
   `streamable-http` entries, only `https` (or loopback in tests). **Credentials never come from the registry**: they stay in Agents' own connector secrets
   (OpenBao by reference), and a server with none configured is attached without any. Tool names made safe as for Data's own MCP server; writes need approval.
3. **Choice is audited and shown:** which skill versions and servers a chat used, in the run record (Agents' own audit).
4. **Tests + proof:** unit tests with a fake registry door (allowed, 404, moved alias, wrong digest, git without digest, http URL refused, secret in the
   registry ignored); extend `scripts/data_integration_smoke.py` against real processes: ana registers a skill and an MCP server through Data, an agent of her
   workspace uses both, bob's agent cannot.

## Done means
`ruff` clean, `pytest -n 4 server/agents/tests` and touched runtime tests pass, `make spec` if routes change; handoff `notes/ag-registries-handoff.md` with smoke
output and what you could not run. Short commit subjects, no trailers; do not merge or push.
