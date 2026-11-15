# Review the doors, the access plug-ins and the pipelines module (branch task/cp-review-doors)

Track: **T-CORE** (work item; suggested hands: Copilot). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
A hostile security and correctness review of what the lead built for MLflow and Airflow, with tests for what is missing.

## Read first
`docs/process/integrating-a-tool.md`, `docs/proposals/0013-mlflow-native-auth.md`, `0014-airflow-in-the-console.md`; code: `server/server/src/ai/mlflow/{door,native,ui}.rs`, `compute/pipelines/{door,service,api,model}.rs`, `governance/workspaces/ui_session.rs`, `deploy/mlflow/loamz_auth.py`, `deploy/airflow/loamz_airflow/`, `scripts/airflow-spike.sh`, `scripts/gateway-spike.sh`.

## You own
`server/server/tests/it/` (new test files only: `doors_security.rs`, `pipelines_more.rs`), `notes/review-doors.md`. You change no production code: findings go in the note with a failing test where you can write one.

## Rules for this kind of task
Tests follow the style of `tests/it/pipelines.rs`; no network beyond loopback.

## Deliverables (one `- [ ]` each in `notes/cp-review-doors-todo.md`)
1. Try to get past each door: another workspace's host with this workspace's cookie, an expired and a reused ticket, a path that escapes the pass list (encodings, `..`, double slashes, backslashes), methods that should not pass, headers that should not be forwarded, response headers that leak, a cookie from MLflow's origin on Airflow's.
2. Access plug-ins: every route class of MLflow 3.18's auth validators and Airflow 3.4's routes that the pages use is either allowed on purpose or refused (list the ones allowed; write a test that fails when a new route class appears unmapped: count them from the installed packages).
3. Pipelines: definition injection (YAML, cron, step ids, file paths), the step key (timing, reuse, replay), a step after the owner lost access or is being erased, two servers dispatching the same run key at once, a dropped pipeline's file and history.
4. Write `notes/review-doors.md`: findings ranked by severity with a reproduction each; failing tests marked `#[ignore = "finding N"]` so the lead can fix and unignore.

## Out of scope
Fixing production code, console code.

## Done when
The note exists with reproductions; every finding that can be a test is one.
- `notes/cp-review-doors-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.

Take it in small steps: one door or plug-in per request, committing the findings note after each; the note is the resume point.
