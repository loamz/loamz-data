# Superset, ready for production (branch task/cx-superset-production)

Read `tasks/README.md`, `AGENTS.md`, `docs/ops/superset.md` and `docs/product/stability-plan.md` (lane B, item 2). Worktree
`../loamz-data-cx-superset-production`. Test rule: 2 minutes.

## Do
1. **Redis** for Superset's cache, rate limits and (if you use it) async queries: in `deploy/dev/compose.yml`, `scripts/lib-superset.sh` and
   `superset_config.py` (password by reference, loopback only). Say what is cached per person and prove bob never gets ana's cached rows (row filters
   and our per-person identity must be part of the cache key): this is the security point of the task.
2. **Long queries:** a statement past the web timeout must not die in the frame. Use Superset's own async path (Celery) only if the query still runs as
   the person without a standing credential that can act as anyone; otherwise say so and set honest timeouts and messages instead.
3. **Upgrade rule:** `scripts/superset-spike.sh` runs headless and exits non-zero on any failure, so a version bump is "rerun it".
4. **Dashboards as code:** export and import a workspace's dashboards through Superset's own API, as a script, idempotent.
5. **The deploy role** (`../loamz-deploy/roles/superset/`, uncommitted, never run): lint it, add Redis, and run it against a throwaway container or VM
   if you can; if you cannot, say exactly what is unproven. That repo has the lead's other uncommitted changes: do not commit there; list your files.

## Done means
`scripts/full-check.sh --quick` passes, the spike passes, the cache isolation proof is a script with its output in
`notes/cx-superset-production-handoff.md`. Commit on your branch; do not merge, do not touch the dev stack on 8020/5180/8097 while testing (start
your own).
