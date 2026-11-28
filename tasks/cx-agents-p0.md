Owner: Codex (Agents repo only; starts when back from its limit). The lead does the other P0 items in `../loamz-agents-p0`: do not touch those (listed below).

# P0, the part for Codex: secrets and upgrades (repo `../loamz-agents`, new worktree `../loamz-agents-p0-secrets`, branch task/p0-secrets from main)
Read `../loamz-agents/CLAUDE.md`, `docs/product/agents-enterprise-plan.md` (here), `tasks/README.md`. Data (`../loamz-data`) is read-only for you. No new features.

## Do (commit after each)
1. **Connector and workspace OAuth tokens are stored in plain text** (`features/governance/connector_tokens/service.py:23`, `workspace_oauth/service.py:22`,
   both `TODO: encrypt at rest`). Secrets are OpenBao's and nowhere else (Data's rule): store only a **reference** (`path#key`) in the table and the value in OpenBao
   (KV v2 over HTTP, token or AppRole as Data's `kernel/secrets.rs` does), with TTL kept. A reference that cannot be read means the connector is "not connected", never
   a stale token. Never log values. Tests with a real OpenBao (dev container) or its HTTP contract; and a test that a database dump holds no token.
2. **Versioned migrations.** Each feature store creates its tables in `init()`, so there is no upgrade path. Add one migration mechanism for the Agents server (SQLite and
   Postgres), baseline = today's schema, a `schema_version` table, `loamz-agents migrate` and run-on-start behind a setting; every later change is a migration.
   Upgrade test: apply every migration on a database made by the previous commit (build it from `git worktree` of `HEAD~1`), start the server, `/health/ready`.
   This overrides the repo's "no backward compatibility" note for the database only; say so in CLAUDE.md.
3. Tell me in the handoff which stores still bypass the mechanism.

## Not yours (the lead has them in `../loamz-agents-p0`): fake `pipelines.run`, no-op `triggers.handle_incoming`, `"sk-placeholder"`, the summary placeholder, fail-closed resume.

## Done means
`ruff` clean, `pytest -n 4 server/agents/tests` passes, `make spec` if routes change; handoff `notes/p0-secrets-handoff.md`. Short subjects, no trailers; do not merge or push.
