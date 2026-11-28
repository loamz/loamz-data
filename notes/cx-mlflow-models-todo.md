# Todo: cx-mlflow-models

- [x] Logged models: create, get, finalize, delete, tags, params, search, list files (`ai/mlflow/models.rs`); route patterns in `model.rs`
- [x] Their files: `<experiment>/models/<m-id>/artifacts/<path>` in `artifacts.rs` (a holder kind), READY takes no more files
- [x] Versions of a model: only a READY logged model; the server writes `source`; `get-download-uri`
- [x] A serve run's files: `GET /api/v1/agent/serve/{run}/files` and `/files/{path}`; version fixed once per run; `serving.model.read` audited
- [x] Focused tests on SQLite and Postgres (`tests/it/mlflow_models.rs`), route unit tests, layering, spec agreement
- [x] Clippy clean for `loamz-data-server --all-targets`
- [x] `scripts/mlflow-model-smoke.sh` run for real; its output pasted in `notes/cx-mlflow-models-handoff.md`
