# Finish line, Codex's part (2026-11-29)

Three independent tasks, in this order. Commit each one as soon as it is done; do not wait for the next. The lead works in `loamz-data` and in the
running dev stack at the same time, so **never edit `loamz-data`, never start, stop or kill a running service, and never call a real model**.
No secrets in code, logs or notes. Subjects under 100 characters, no trailers (the hook rejects them). Build a whole task first, then test once.

## 1. A `pipeline` step in workflows (`loamz-agents`, new worktree `../loamz-agents-pipestep`, branch `task/cx-pipeline-step`)
A workflow step that runs a Loamz Data pipeline and waits for it.

- Definition (`server/runtime/.../kernel/agents/workflow_def.py`): kind `pipeline`, fields `pipeline` (the pipeline's id, required) and
  `params` (name to value; a string may hold `{{params.x}}` or `{{steps.id.result.y}}`, rendered as the agent prompt is).
- Interpreter (`kernel/agents/workflow.py`): the runtime must not know Data. Run it through an injected executor, as agent steps are
  (`StepExecutor`, `step_factory`). Honour `timeout_s` and `retry`. Waiting must be durable: sleep between polls with the runtime's timers, hold
  no worker while the pipeline runs, and never start the pipeline twice after a restart (record the started run id in the journal first).
- Executor (`server/agents/.../features/automation/workflows/executor.py`): call Data **as the run's own authority** (`ctx.auth`), the way
  `automations/events.py` calls it. `POST /api/v1/workspaces/{ws}/pipelines/{id}/runs` (`{"params": {...}}`), then read
  `GET …/pipelines/{id}/runs` until that run is `success` or `failed`. 409 with "starting" means try again shortly. The contract is
  `../loamz-data/specs/data/v1/openapi.yaml` (read only). 404 from Data stays "not found": say nothing more.
- Result: `{"run_id", "state", "duration_ms"}`; `failed` fails the step with a short error.
- Tests with a fake Data (`httpx.MockTransport` or the fake used by the automations tests): success, failure, starting then success, restart does
  not start a second run, another person gets nothing. Regenerate the spec (`make spec`). `make check` must pass.

## 2. Worker units and a load test (`loamz-deploy`)
`loamz-deploy` has uncommitted work that is not yours: **do not revert, reformat or commit it**. Add new files; if a change to an existing file is
needed, keep it small and list it in your note. Nothing is run against a real server.

- Ansible for Loamz Agents' roles as they exist in `roles/agents`: the API and the background worker as separate systemd units with restart,
  memory limit and a health check, settings from a template, secrets only from the secrets store the other roles use.
- `scripts/load-test.py`: against a base URL and a token given on the command line (never stored): N parallel people listing pipelines and
  workflows and starting a no-model workflow; prints p50, p95, p99, error count; exits non-zero above thresholds given as flags.
- `ansible-playbook --syntax-check` and a template render check; say plainly what could not be verified without a server.

## 3. What an approval and a trigger cost at scale (`loamz-agents`, same worktree as task 1)
`workflows/service.py::approvals` reads every waiting run's journal on each call, and `_status` now reads the journal of every suspended run in a
list. Replace with a table of open approvals written when the journal event is, removed when decided, cancelled or finished, and covered by the
person and tenant erase. The existing tests must pass unchanged; add one for erase and one for cancel.

## Done means
A note `notes/cx-finish.md` in each repo you touched: what was done, the test output as it was, and what is not verified. Then tell the lead.
