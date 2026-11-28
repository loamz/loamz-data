# The MLflow client's requests (pinned: mlflow 3.18.0)

Recorded by `bench/mlflow_contract.py` from the standard client running the operations the beta supports, against a stock server. It is the starting point for the gateway's allow-list (proposal 0008): each row is one method and path the client used, the steps that caused it, and the JSON fields it sent. `gateway` is `built` for a route in the current Rust allow-list, `refuse` when the request supplies its own URL, path or storage location, and `planned` otherwise. Re-run it when the pinned version changes and diff the result.

| method | path | steps | json fields sent | gateway | bearer sent |
|---|---|---|---|---|---|
| GET | `/api/2.0/mlflow-artifacts/artifacts` | registry, runs | - | built | yes |
| GET | `/api/2.0/mlflow-artifacts/artifacts/{n}/models/m-{id}/artifacts/MLmodel` | registry | - | built | yes |
| PUT | `/api/2.0/mlflow-artifacts/artifacts/{n}/models/m-{id}/artifacts/MLmodel` | registry | - | built | yes |
| GET | `/api/2.0/mlflow-artifacts/artifacts/{n}/models/m-{id}/artifacts/conda.yaml` | registry | - | built | yes |
| PUT | `/api/2.0/mlflow-artifacts/artifacts/{n}/models/m-{id}/artifacts/conda.yaml` | registry | - | built | yes |
| GET | `/api/2.0/mlflow-artifacts/artifacts/{n}/models/m-{id}/artifacts/python_env.yaml` | registry | - | built | yes |
| PUT | `/api/2.0/mlflow-artifacts/artifacts/{n}/models/m-{id}/artifacts/python_env.yaml` | registry | - | built | yes |
| GET | `/api/2.0/mlflow-artifacts/artifacts/{n}/models/m-{id}/artifacts/python_model.pkl` | registry | - | built | yes |
| PUT | `/api/2.0/mlflow-artifacts/artifacts/{n}/models/m-{id}/artifacts/python_model.pkl` | registry | - | built | yes |
| GET | `/api/2.0/mlflow-artifacts/artifacts/{n}/models/m-{id}/artifacts/requirements.txt` | registry | - | built | yes |
| PUT | `/api/2.0/mlflow-artifacts/artifacts/{n}/models/m-{id}/artifacts/requirements.txt` | registry | - | built | yes |
| GET | `/api/2.0/mlflow-artifacts/artifacts/{n}/traces/tr-{id}/artifacts/traces.json` | evaluation, traces | - | built | yes |
| PUT | `/api/2.0/mlflow-artifacts/artifacts/{n}/traces/tr-{id}/artifacts/traces.json` | evaluation, traces | - | built | yes |
| PUT | `/api/2.0/mlflow-artifacts/artifacts/{n}/{id}/artifacts/d.json` | runs | - | built | yes |
| GET | `/api/2.0/mlflow-artifacts/artifacts/{n}/{id}/artifacts/note.txt` | runs | - | built | yes |
| PUT | `/api/2.0/mlflow-artifacts/artifacts/{n}/{id}/artifacts/note.txt` | runs | - | built | yes |
| PUT | `/api/2.0/mlflow-artifacts/artifacts/{n}/{id}/artifacts/t/t.txt` | runs | - | built | yes |
| POST | `/api/2.0/mlflow/experiments/create` | evaluation, experiments, traces | name | built | yes |
| POST | `/api/2.0/mlflow/experiments/delete` | experiments | experiment_id | built | yes |
| POST | `/api/2.0/mlflow/experiments/delete-experiment-tag` | experiments | experiment_id, key | built | yes |
| GET | `/api/2.0/mlflow/experiments/get` | evaluation, experiments, traces | - | built | yes |
| GET | `/api/2.0/mlflow/experiments/get-by-name` | evaluation, experiments, traces | - | built | yes |
| POST | `/api/2.0/mlflow/experiments/restore` | experiments | experiment_id | built | yes |
| POST | `/api/2.0/mlflow/experiments/search` | experiments | max_results, view_type | built | yes |
| POST | `/api/2.0/mlflow/experiments/set-experiment-tag` | experiments | experiment_id, key, value | built | yes |
| POST | `/api/2.0/mlflow/experiments/update` | experiments | experiment_id, new_name | built | yes |
| POST | `/api/2.0/mlflow/logged-models` | registry | experiment_id, name, source_run_id, tags | built | yes |
| GET | `/api/2.0/mlflow/logged-models/m-{id}` | registry | - | built | yes |
| PATCH | `/api/2.0/mlflow/logged-models/m-{id}` | registry | model_id, status | built | yes |
| PATCH | `/api/2.0/mlflow/logged-models/m-{id}/tags` | registry | tags | built | yes |
| POST | `/api/2.0/mlflow/logged-models/search` | registry, runs | experiment_ids, filter | built | yes |
| GET | `/api/2.0/mlflow/metrics/get-history` | runs | - | built | yes |
| POST | `/api/2.0/mlflow/model-versions/create` | prompts, registry | description, model_id, name, run_id, source, tags | built (a model's: only a READY logged model; the source is written by the server) | yes |
| DELETE | `/api/2.0/mlflow/model-versions/delete` | registry | name, version | built | yes |
| GET | `/api/2.0/mlflow/model-versions/get` | prompts, registry | - | built | yes |
| GET | `/api/2.0/mlflow/model-versions/get-download-uri` | registry | - | built | yes |
| GET | `/api/2.0/mlflow/model-versions/search` | registry | - | built | yes |
| POST | `/api/2.0/mlflow/model-versions/set-tag` | registry | key, name, value, version | built | yes |
| DELETE | `/api/2.0/mlflow/registered-models/alias` | registry | alias, name | built | yes |
| GET | `/api/2.0/mlflow/registered-models/alias` | prompts, registry | - | built | yes |
| POST | `/api/2.0/mlflow/registered-models/alias` | prompts, registry | alias, name, version | built | yes |
| POST | `/api/2.0/mlflow/registered-models/create` | prompts, registry | description, name, tags | built | yes |
| DELETE | `/api/2.0/mlflow/registered-models/delete` | registry | name | built | yes |
| GET | `/api/2.0/mlflow/registered-models/get` | prompts, registry | - | built | yes |
| POST | `/api/2.0/mlflow/registered-models/get-latest-versions` | registry | name | planned | yes |
| POST | `/api/2.0/mlflow/registered-models/rename` | registry | name, new_name | planned | yes |
| GET | `/api/2.0/mlflow/registered-models/search` | prompts, registry | - | built | yes |
| POST | `/api/2.0/mlflow/registered-models/set-tag` | prompts, registry | key, name, value | built | yes |
| PATCH | `/api/2.0/mlflow/registered-models/update` | registry | description, name | built | yes |
| POST | `/api/2.0/mlflow/runs/create` | evaluation, registry, runs | experiment_id, run_name, start_time, tags, user_id | built | yes |
| POST | `/api/2.0/mlflow/runs/delete` | runs | run_id | built | yes |
| POST | `/api/2.0/mlflow/runs/delete-tag` | runs | key, run_id | built | yes |
| GET | `/api/2.0/mlflow/runs/get` | evaluation, registry, runs | - | built | yes |
| POST | `/api/2.0/mlflow/runs/log-batch` | evaluation, runs | metrics, params, run_id, tags | built | yes |
| POST | `/api/2.0/mlflow/runs/log-inputs` | evaluation, runs | datasets, run_id | built | yes |
| POST | `/api/2.0/mlflow/runs/log-metric` | runs | key, run_id, run_uuid, step, timestamp, value | built | yes |
| POST | `/api/2.0/mlflow/runs/log-parameter` | runs | key, run_id, run_uuid, value | built | yes |
| POST | `/api/2.0/mlflow/runs/outputs` | registry | models, run_id | built | yes |
| POST | `/api/2.0/mlflow/runs/restore` | runs | run_id | built | yes |
| POST | `/api/2.0/mlflow/runs/search` | runs | experiment_ids, filter, max_results, run_view_type | built | yes |
| POST | `/api/2.0/mlflow/runs/set-tag` | evaluation, runs | key, run_id, run_uuid, value | built | yes |
| POST | `/api/2.0/mlflow/runs/update` | evaluation, registry, runs | end_time, run_id, run_uuid, status | built | yes |
| POST | `/api/2.0/mlflow/traces/delete-traces` | traces | experiment_id, request_ids | planned | yes |
| POST | `/api/2.0/mlflow/traces/link-to-run` | evaluation | run_id, trace_ids | planned | yes |
| DELETE | `/api/2.0/mlflow/traces/tr-{id}/tags` | traces | key | planned | yes |
| PATCH | `/api/2.0/mlflow/traces/tr-{id}/tags` | traces | key, value | planned | yes |
| GET | `/api/3.0/mlflow/server-info` | runs | - | built | yes |
| POST | `/api/3.0/mlflow/traces` | evaluation, traces | trace | planned | yes |
| POST | `/api/3.0/mlflow/traces/search` | evaluation, traces | filter, locations, max_results | planned | yes |
| GET | `/api/3.0/mlflow/traces/tr-{id}` | evaluation, traces | - | planned | yes |
| POST | `/api/3.0/mlflow/traces/tr-{id}/assessments` | evaluation, traces | assessment | planned | yes |
| POST | `/v1/traces` | evaluation, traces | - | planned | yes |
| GET | `/version` | traces | - | built | yes |

73 distinct requests.

## What this shows for the gateway

- **A prompt is a registered model.** Registering, loading, aliasing and searching a prompt uses the `registered-models` and `model-versions` endpoints, the same ones a model uses. The gateway must tell the two apart (by the tag and the securable kind) and authorize a prompt call as a prompt.
- **Saving a model also uses `logged-models` and `runs/outputs`,** not only the registry: four more endpoints that link a model to a run and an experiment, so each link is something to authorize. A logged model is the experiment's: SELECT reads it, MODIFY changes it, its `source_run_id`, a run's `runs/outputs` and a metric's `model_id` must name the same experiment. Its files are kept by the gateway at `<experiment>/models/<m-id>/artifacts/`, and a model finalized READY takes no more. With MLflow's own workspaces every address it gives a client starts `workspaces/<id>/`; the gateway accepts only this workspace's own.
- **Logged-model routes carry the id in the path** (`logged-models/m-<hex>`, `/tags`, `/tags/<key>`, `/params`, `/artifacts/directories`), so the allow-list has path patterns (`model::logged_model_route`) as well as fixed names; the id and a tag's key are checked before anything else.
- **GenAI evaluation uses five examples and one code scorer.** Its request trace and dataset calls are recorded under `evaluation`.
- **Artifact paths are made of experiment, run and model ids** (`/artifacts/<experiment>/<run>/artifacts/...`, `/artifacts/<experiment>/models/m-<id>/artifacts/...`, `/artifacts/<experiment>/traces/tr-<id>/artifacts/...`): the gateway resolves every segment to a mapped object before it touches a volume, and never lets a client choose the root.
- **Traces use three doors:** the 2.0 endpoints (delete, tags, link to a run), the 3.0 endpoints (create, get, search, assessments) and OTLP at `/v1/traces`. All three need the same checks, and the OTLP one needs its own size and rate limits.
- **`GET /version` and `/api/3.0/mlflow/server-info`** are asked by the client before anything else; the gateway answers them itself.
- **The client sends the bearer token on every call,** so `MLFLOW_TRACKING_TOKEN` carrying a Loamz token works with no client change.
- **Not in this list on purpose:** everything the client did not need (users, webhooks, gateway, deployment, jobs, UI routes). The gateway forwards only what is here once each row has its authorization rule and a test.
