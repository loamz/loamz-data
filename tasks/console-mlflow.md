# MLflow in the console (branch task/console-mlflow)

Complete and demoable. Console only: do NOT change the server or OpenAPI; list any missing API as a gap in your report. Shared design system,
calm screens, plain words, the Principal component for every person shown. The gateway is `/api/v1/workspaces/{ws}/mlflow/` and takes the
console's session token. Build:
1. **Experiment page** (catalog kind `experiment`): runs table from `POST api/2.0/mlflow/runs/search`, a metrics chart for the selected runs
   (`GET api/2.0/mlflow/metrics/get-history`), params and tags, and the run's files (list with `GET api/2.0/mlflow-artifacts/artifacts?path=<exp>/<run>/artifacts`,
   download with `GET .../artifacts/<exp>/<run>/artifacts/<path>`). Compare two runs side by side.
2. **Traces tab** on the experiment: `POST api/3.0/mlflow/traces/search` (body: locations [{type:"MLFLOW_EXPERIMENT", mlflow_experiment:{experiment_id}}],
   max_results; there is no paging token: show "latest 100"). A trace page shows the span tree read from `.../artifacts/<exp>/traces/<trace id>/artifacts/traces.json`.
   Spans whose content was not kept show "content not kept"; never try to show absent content. Traces are private to their maker: an empty list is normal.
3. **Prompt page** (kind `prompt`): versions, the text of each, aliases (set and delete alias) via the registered-models and model-versions calls
   the gateway serves (see docs/design/mlflow-contract.md, column gateway = built).
4. **Model page** (kind `model`): versions and aliases, read-only.
Unit tests for every mapping function; one e2e step that creates data through the real mlflow client (see scripts/compute-smoke.py) or the API;
update docs-site/docs/console. Run `scripts/e2e-run.sh` ONCE at the end.
