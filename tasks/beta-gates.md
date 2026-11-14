# Beta release gates for the MLflow gateway (branch task/beta-gates)

Make what is built release-ready for the first customer. You MAY fix server code: fix every finding you can fix in a few lines; for anything
bigger leave a failing `#[ignore = "finding: ..."]` test and describe it.
1. Read notes/0008-review.md and the amendments in docs/proposals/0008-ai-phase.md. For every gate that applies to what is BUILT (experiments,
   runs, registry and prompts, run files, traces; NOT otlp, evaluations or functions) write the test that proves it, in server/server/tests/it/
   (SQLite and Postgres): cross-workspace and cross-organization ids, hidden objects (404 everywhere), search/count/paging leaks, grant and policy
   changes taking effect at once, drop and erase of an experiment/model/prompt removing MLflow's copy, its map rows and its files, crash recovery
   of uploads (sweep), the trace guard, abuse limits (body size, rate, quotas).
2. `docs/product/beta-checklist.md`: a table of every gate, its test, its state (proven / not built / finding). Honest.
3. `experiments/delete` in MLflow is a soft delete: make sure drop/erase leaves nothing readable, and write in the checklist that the deploy
   role must run `mlflow gc` on a schedule.
4. A hostile read of server/server/src/ai/mlflow/{service,registry,traces,artifacts,guard}.rs for authorization gaps (a missing check before a
   forward, an id taken from the body but checked from the query, a path that reaches MLflow outside the route table). Each finding:
   file:line, input, expected, actual, with a test.
