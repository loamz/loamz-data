# Stabilise: the browser test, the flaky test, and the agent's own gateway access (branch task/cx-stabilize)

Read `tasks/README.md`, `AGENTS.md`, `CLAUDE.md`, `docs/product/stability-plan.md`. Worktree `../loamz-data-cx-stabilize` (and `../loamz-agents` on a
branch for item 3). No new features. Antigravity is working in `server/server/src/ai/mlflow/` (tool and skill registries): stay out of it. Heavy
commands through `scripts/heavy.sh`; tests under 2 minutes.

## Already done by the lead (merged into main as `merge task/lead-stabilize`): items 2 (full-check lock, plus the RUSTC_BOOTSTRAP mismatch that was the real cause of
## the recompiling), 4 (agents held to endpoint access: `sp:loamz-agents` in the endpoint's access list) and 3 (your own port-race fix in ../loamz-agents, on your branch).
## Left for you: items 1 and 5, and commit what is in your worktree; `git merge main` first.

## Do, in order (commit after each)
1. **The browser test, `scripts/e2e-run.sh`**, has not run since many merges (SQL Lab replaced our editor, new sidebar groups, serving, knowledge,
   ingestion, agents, MLflow Playground, one look). Run it and fix what fails: the product where it is a real bug, the test where the product changed
   on purpose. It needs port 5180: stop the dev site (`scripts/dev.sh`'s process group) for the run and **start it again afterwards**. Add steps for
   Serving, Knowledge and Connections pages loading, and a viewer who sees only dashboards. List every product bug you found.
2. **`scripts/full-check.sh`**: it releases the build lock between building and testing, so another build slips in and the test stage times out while
   compiling. Make build and tests hold the lock together. Keep the per-stage time budget (waiting excluded).
3. **Agents flaky test** `server/agents/tests/agents/test_product_tools.py::test_tools_come_from_the_manifest_and_a_call_uses_the_exchanged_credential`:
   failed once in a parallel run on a busy machine, passes alone. Find the cause (a flake is a bug) and fix it.
4. **The agent's own access to model endpoints:** Data's gateway checks the person's grant and both parties' workspace membership, but an admin cannot
   restrict which endpoints the acting agents service may use (`ai/gateway/door.rs`, `endpoints.rs`). Elsewhere the rule is "the pair gets what both
   may do" (`kernel/authz.rs` sides): apply it here, so an endpoint's access list must include the agent too. Tests on SQLite and Postgres; 404 for
   what the pair may not use. Say in the handoff how an admin grants it, and add that to the docs.
5. **Upgrade drill:** apply every migration on top of a database made by the previous release commit on `origin/main` before today's merges
   (`dbd6d313`), start the server on it, and report what broke.

## Done means
`scripts/full-check.sh --quick` passes after `git merge main`; the e2e result and the bug list in `notes/cx-stabilize-handoff.md`, with what you
could not run. Short commit subjects, no trailers; do not merge or push.
