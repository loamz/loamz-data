# lead-mlflow-playground todo

- [x] 1. Discover: what MLflow's Playground requests (written in docs/proposals/0015-ai-gateway.md, "Playground", and the handoff)
- [x] 2. Adapter in the MLflow door (ai/gateway/playground.rs, hooked in ai/mlflow/ui.rs)
- [x] 3. Unhide Playground link; sidebar Playground opens MLflow's; our Playground page, route, client code deleted
- [x] 4. Rust tests (SQLite and Postgres): tests/it/gateway.rs the_framed_playground_goes_through_our_door; unit tests in playground.rs
- [x] 5. scripts/mlflow-playground-smoke.py with Playwright (web/e2e/mlflow-playground.mjs), output in notes/lead-mlflow-playground-smoke-output.txt
- [x] 6. Docs and spec (0015, platform map, docs-site shell, openapi)
- [x] 7. clippy, tsc, pnpm test, handoff notes/lead-mlflow-playground-handoff.md
