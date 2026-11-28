# HANDOFF: cx-mlflow-models

- **Changed:**
  - `ai/mlflow/model.rs`: path-pattern routes for logged models (`logged_model_route`, ids and tag keys checked first), `Holder` (run, trace, model) in
    artifact addresses, `workspaces/<id>/` prefix handling, status parsing; unit tests beside the existing route table (which still refuses everything else).
  - `ai/mlflow/models.rs` (new): logged models: create, get, finalize, delete, tags, params, search, file listing, `runs/outputs`, and the check that a metric,
    input or output naming a model names one of the run's own experiment.
  - `ai/mlflow/artifacts.rs`, `store.rs`: a model's files at `mlflow/<experiment>/models/<m-id>/<path>` with a run's quotas, state machine and audit.
  - `ai/mlflow/registry.rs`: a model's version needs a READY logged model; the server writes `source` (`models:/<m-id>`) and the run; `get-download-uri`.
  - `ai/mlflow/serve_files.rs` (new), `compute/serving/{model,service,store}.rs`: `GET /api/v1/agent/serve/{run}/files[/{path}]`; the version is fixed once on the
    run's spec (`resolved`); the endpoint status says `served_version`; reads audited as `serving.model.read`.
  - `specs/data/v1/openapi.yaml`, `docs/design/mlflow-contract.md`, `tests/it/mlflow_models.rs` (4 subjects, SQLite and Postgres).
  - `scripts/mlflow-model-smoke.sh` (own server and MLflow, fresh database, free port; also starts a real runner when gVisor and the serving image exist) and `.py`.
- **Decisions and why:**
  - The agent routes live in `ai/mlflow/serve_files.rs`, not `compute/serving/`: they must ask MLflow for the version, and the layering rule (compute < mlflow) forbids
    compute calling mlflow. They take the lease, the owner's current right to read the model, and the version pin from `compute::serving::service` (`lease`, `fix`).
  - Whether a model is READY is our own mark (a `logged_model_ready` row in `mlflow_objects`, written with the audit entry in one transaction that takes the model's
    row first, as every upload does): so an upload and a finalize cannot both win, and no migration was needed. MLflow is told after; saying READY again is allowed.
  - A READY model is not deleted or changed on its own (a version may name it); it goes with its experiment. An open model is deleted by closing it first
    (`logged_model_deleting` row), then MLflow's record, the bytes, the rows; a retry finishes it.
  - A model's files cannot be deleted one by one through the artifact route.
  - The client names a finalize status `LOGGED_MODEL_READY` (found by the smoke, not the docs); numbers and names are both taken.
  - MLflow's registry keeps no model id beside a version (only `source`), so the pin reads `models:/<m-id>` from `source`, which only the gateway wrote.
  - With MLflow's own workspaces every proxied address starts `workspaces/<id>/`: only this workspace's own is accepted (found by the smoke).
- **Known limitations:**
  - `scripts/lib-mlflow.sh` (not mine) starts MLflow with `--default-artifact-root <folder>`: a client on the same computer then writes model files into that folder
    itself and never through the gateway. The smoke starts MLflow with `--artifacts-destination <folder> --serve-artifacts` (proxied) instead; `dev.sh`, `e2e-run.sh` and the
    deploy should do the same. Not changed here.
  - Version `source` shown to clients is `models:/<m-id>`; a version whose logged model is later removed with its experiment is a dangling name (serving answers not found).
  - Tags and params are audited, not size-limited beyond MLflow's own limits.
  - The full suite and `scripts/full-check.sh` were not run (the brief says focused tests only).
- **Not tested:**
  - Other flavors than scikit-learn; models over the runner's limits; a server with MLflow absent for the serve routes (503 path by code only).
  - Races between a finalize and an upload on two servers at once (the row lock is the same one the artifact quotas use; tested only by sequence).
  - Cleanup of RustFS objects the smoke leaves under its own workspace folders (the bucket is shared with the dev stack; ids are fresh).
- **Risks introduced:**
  - Two new marker kinds in `mlflow_objects` (`logged_model_ready`, `logged_model_deleting`); anything that lists that table by securable sees them (`of_securable` ignores unknown kinds).
  - `ServeSpec` gained an optional `resolved`; `runs.spec` of a serve run is rewritten once, compare-and-set.
  - The shared target folder: another worktree's build replaces `target/debug/loamz-data`; the smoke script builds, copies and checks the copy is this tree's.
- **Checks run and why** (all on the tree merged with main at `b81a8af7`, under `scripts/heavy.sh`):
  - `cargo test -p loamz-data-server --lib -- ai::mlflow`: 15 passed.
  - `cargo test -p loamz-data-server --test it -- isolation:: serving:: the_routes mlflow_models:: mlflow:: mlflow_native:: --include-ignored` (SQLite and Postgres): 52 passed, 12 s.
  - `cargo test -p loamz-data-server --test layering`: 4 passed. `cargo clippy -p loamz-data-server --all-targets`: no warnings.
  - `scripts/mlflow-model-smoke.sh` (real MLflow 3.18 client, MLflow with its roles and workspaces, real runner in gVisor with the serving image), output:

```
PASS  log_model inside a run registers version 1 of nyc.main.fare_model
PASS  the version's source is a logged model m-7ecc892d052d4717a5c437ec2bf642d9
PASS  log_model outside a run registers version 2
PASS  the version points at its logged model
PASS  get-download-uri answers models:/<m-id>
PASS  the logged model is READY
PASS  pyfunc.load_model(models:/nyc.main.fare_model/1).predict matches the trained model
PASS  pyfunc.load_model(models:/nyc.main.fare_model@champion).predict matches the trained model
PASS  pyfunc.load_model(models:/nyc.main.fare_model/2).predict matches the trained model
PASS  bob: load_model models:/…/1 answers not found
PASS  bob: get the registered model answers not found
PASS  bob: get the logged model answers not found
PASS  bob: log a model into the experiment answers not found
PASS  bob: a file of the model answers 404
PASS  the agent leases the serve run
PASS  the run's version is fixed from the alias: 1
PASS  the files are the model's: MLmodel, conda.yaml, input_example.json, model.skops, python_env.yaml, requirements.txt, serving_input_example.json
PASS  the alias moved to 2; this run still has 1
PASS  MLmodel: the run reads the bytes ana downloads (1121)
PASS  conda.yaml: the run reads the bytes ana downloads (198)
PASS  input_example.json: the run reads the bytes ana downloads (84)
PASS  model.skops: the run reads the bytes ana downloads (5690)
PASS  python_env.yaml: the run reads the bytes ana downloads (98)
PASS  requirements.txt: the run reads the bytes ana downloads (89)
PASS  serving_input_example.json: the run reads the bytes ana downloads (148)
PASS  a path out of the folder is not there
PASS  a person's token is not an agent
PASS  the endpoint starts on the runner's machine
PASS  /invocations answers the trained model's predictions (first answer after 14 s)
PASS  the endpoint is ready and says it serves version 1
PASS  bob: /invocations answers 404
PASS  bob: the endpoint answers 404
PASS  stop ends the run, its sandbox and the model's folder
mlflow model smoke: all checks passed
```
  - Not run: `make quick` / `full-check.sh` (no report file to paste), the gVisor test in `server/runner/tests/serving.rs`, the web tests.
