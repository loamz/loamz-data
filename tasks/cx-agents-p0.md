Owner: Codex (Agents repo only; starts when back from its limit). The lead does the other P0 items in `../loamz-agents-p0`: do not touch those (listed below).

# P0, the part for Codex: sealing keys from OpenBao and an upgrade drill (repo `../loamz-agents`, new worktree `../loamz-agents-p0-secrets`, branch task/p0-secrets from main)
Read `../loamz-agents/CLAUDE.md`, `docs/product/agents-enterprise-plan.md` (here), `tasks/README.md`. Data (`../loamz-data`) is read-only for you. No new features.

## Do (commit after each)
Reading the code showed both items below were already built (the first inventory was wrong): connector and workspace tokens are sealed with AES-GCM
(`bootstrap/sealing.py`, key ring; the lead added `sealing.require_keys`), and every store goes through `loamz.engine.sql.migrate`. What is left:
1. **Keys by reference.** Sealing keys come from the environment (`LOAMZ_AGENTS_SEALING__KEYS`). Read them from OpenBao by reference (`path#key`, KV v2 over HTTP,
   token or AppRole as Data's `kernel/secrets.rs` does), the same as every other secret; rotate by adding a key id. A test with the dev OpenBao.
2. **Upgrade drill for Agents:** build a database with the previous commit (`git worktree` of `HEAD~1`), start the current server on it, `/health/ready`, and report what broke.
3. Check `schedules/store.py` (its first script drops old tables) and list any migration script that is destructive.

## Not yours (the lead has them in `../loamz-agents-p0`, done): the fake pipelines and no-op triggers (deleted, rebuilt in P2), `"sk-placeholder"`, the summary placeholder.

## Done means
`ruff` clean, `pytest -n 4 server/agents/tests` passes, `make spec` if routes change; handoff `notes/p0-secrets-handoff.md`. Short subjects, no trailers; do not merge or push.
