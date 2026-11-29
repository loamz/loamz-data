# P3 follow-ups for Agents (Codex; repo `../loamz-agents`, new worktree `../loamz-agents-p3b`, branch `task/p3-followups` from main)
Read `../loamz-agents/CLAUDE.md`, `docs/product/agents-enterprise-plan.md` (here), `tasks/README.md` ("build first, test once": write all four, then one test run), and the P3 handoff `../loamz-agents/notes/p3-governance-handoff.md`.
Not yours (the lead has them in `../loamz-agents-w1`): `features/automation/workflows/`, `kernel/agents/workflow*.py`. Not the console. Data is read-only.

## Do (commit after each)
1. **Spend reservation.** Today the cost limit is checked between model calls, so a call in flight can overshoot. Before a call, reserve its worst case (max output tokens × the model's price, plus the input) against the run's budget; refuse when the reservation does not fit; settle to the real cost after. A model with no known price: no dollar limit is claimed for that run (say so in the run's limits in the API), never a refusal (free and stub models must keep working). Code: `kernel/runtime/context.py` (`llm`, `_enforce_budget`), the store's spend.
2. **Erase, verified.** Agent delete and person and tenant erase must leave nothing of them in any store: directory, versions, audit (as the law allows: say what is kept and why), conversations, memory, files, automations, and the runtime journal (runs, events, signals of their runs). Add a test that lists every table in both databases and fails when a row of the erased person or agent remains, so a new table without an eraser fails the test.
3. **Automations hardening.** A firing lease so two workers never fire the same trigger; dedupe per Data event (`event id` → at most one run); loop protection (an automation started by an event its own run caused stops after a depth, and a rate cap per automation); a per-workspace cap on running automations.
4. **Flaky test.** `tests/agents/test_product_tools.py::test_tools_come_from_the_manifest_and_a_call_uses_the_exchanged_credential` once took the whole suite to 131 s and failed; alone it passes in 2 s. Find the wait (a real network call or a timeout) and remove it.

## Rules
404 never 403; every change and its audit in one transaction; strict typing, no `Any`; migrations through `loamz.engine.sql.migrate`, never destructive; no shims.

## Done means
`ruff` clean; one run of each suite: `cd server/agents && env -u VIRTUAL_ENV uv run --package loamz-agents-server --extra models --extra console --all-groups pytest -n 4 -q` and `cd server/runtime && env -u VIRTUAL_ENV uv run --package loamz-runtime --extra openai --extra anthropic --extra gemini --extra web --extra mcp --extra code --extra tools --extra testing --all-groups pytest -n 4 -q` (the `env -u` matters: the variable points at another checkout); handoff `notes/p3b-handoff.md` (changed, decisions, not tested, risks). Short subjects, no trailers; do not merge or push. If a test run fails, report the first failure's traceback, do not stop without it.
