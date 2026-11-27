# cx-quality-check-step todo

- [x] Model: kind `check` with `sql`, `expect {column, op, value}`, `on_fail`; validation limits and the Airflow file (unchanged: the file never holds the statement).
- [x] Dispatch: run the statement as the owner like a `sql` step, wait for the result (up to the step timeout), evaluate, record `quality_results`, fail or warn. Because the operator waits on run state, a failing check must make the Loamz run itself `failed` with a clear message, or the dispatcher returns a `warn` state the operator treats as success: choose and document.
- [x] Route `GET /api/v1/workspaces/{ws}/tables/{id}/quality` (checks that name the table in their statement, latest result each plus the last 30), SELECT on the table.
- [x] Unit tests for the model; integration tests for pass, fail, warn.
- [x] Spec, verification, and handoff document `notes/cx-quality-check-step-handoff.md`.
