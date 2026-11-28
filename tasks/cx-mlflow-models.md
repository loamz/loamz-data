# Models get versions: MLflow 3 logged models through the gateway (branch task/cx-mlflow-models)

Read `tasks/README.md` first. Server only: `server/server/src/ai/mlflow/`, the agent routes in `compute/serving/`, tests, the spec. Follow the
2-minute test rule in `CLAUDE.md`. Worktree `../loamz-data-cx-mlflow-models`.

## Why
Serving has nothing to serve. `ai/mlflow/registry.rs` refuses a model's version ("versions of a model need the artifact store: not yet") and
`service.rs` answers every logged-model search with an empty list. MLflow 3.18's client logs a model as a **logged model** (`m-…`) whose files
are under `<experiment>/models/<m-id>/artifacts/`, then registers a version whose source is `models:/<m-id>`. Make that work through the
gateway, as the caller, the way runs and traces already work. The runner half of serving (fetch the files, start the scoring server, relay)
is the lead's and uses the contract in step 4.

## Do
1. **Logged models** (MLflow's own REST shapes under `/api/2.0/mlflow/logged-models`): create, get, finalize (PATCH status), delete, set and
   delete tag, log params, search, list artifacts. Creating needs MODIFY on the experiment (as creating a run does); reading needs SELECT.
   Record each `m-…` in `mlflow_objects` (kind `logged_model`) against its experiment, as runs are. A `source_run_id` must be a run of the
   same experiment. Search returns only models of experiments the caller may read.
2. **Their files:** `artifacts.rs` accepts `<experiment>/models/<m-id>/artifacts/<path>` beside runs and traces (in `model.rs::artifact_path`,
   a holder kind instead of `trace: bool`), kept at `mlflow/<experiment>/models/<m-id>/<path>`, with a run's quotas, upload state machine and
   audit. A model finalized READY takes no more files.
3. **Versions of a model:** `version_create` for a registered model accepts only a logged model: the client's `model_id` (or a
   `source: models:/<m-id>`). The server writes `source` itself, never the client's path. It needs MODIFY on the registered model, SELECT on
   the logged model's experiment, and the logged model READY. `get-download-uri` answers `models:/<m-id>`. Prompts keep their path.
4. **A serve run's files** (contract for the runner):
   - `GET /api/v1/agent/serve/{run}/files` → `{"version": "3", "logged_model": "m-…", "files": [{"path": "MLmodel", "size": 123}, …]}`
   - `GET /api/v1/agent/serve/{run}/files/{path}` → the bytes.

   Only with the agent's own secret, only for its live serve run (leased, not ended). The version is resolved once per run (an alias becomes
   a version at the first call and is kept on the run), so every file comes from one version and the endpoint's status can say which. The
   owner's current right to read the model is checked as at heartbeat. Each file read is audited (`serving.model.read`). Anything else: 404.
5. **Proof:** a focused test per route on SQLite and Postgres, and `scripts/mlflow-model-smoke.py`: as ana, train a small scikit-learn model
   (`~/.cache/loamz/mlflow-venv` has scikit-learn 1.9.1), `mlflow.sklearn.log_model(..., registered_model_name="nyc.main.fare_model")`,
   then `mlflow.pyfunc.load_model("models:/nyc.main.fare_model/1").predict(...)`; bob, with no grant, gets "not found" for both. Run it against
   your own server (fresh database, free port, its own MLflow: see how `scripts/e2e-run.sh` and `scripts/lib-mlflow.sh` start them). Do not
   touch the dev stack on 8020.

## Done means
Focused tests and `tests/layering.rs` pass; the smoke is green and its output is in `notes/cx-mlflow-models-handoff.md`, with anything you
could not check. Commit on your branch; do not merge.
