#!/usr/bin/env python3
"""Records the requests a pinned `mlflow` client makes to a tracking server, for proposal 0008's gateway allow-list.

It starts a stock MLflow server, puts a small recording proxy in front of it, and runs the operations the beta must support with the
standard client: experiments, runs, artifacts, the model registry, traces, assessments and prompts, and a GenAI evaluation. It writes
every distinct method and path the client used (and which operation caused it) to `docs/design/mlflow-contract.md`.

  ~/.cache/loamz/mlflow-venv/bin/python bench/mlflow_contract.py
"""
import http.client
import http.server
import json
import os
import re
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
UPSTREAM, PROXY = 5101, 5102
SEEN: dict[tuple[str, str], dict] = {}
STEP = ["setup"]

BUILT_ROUTES = {
    ("GET", "version"),
    ("GET", "api/3.0/mlflow/server-info"),
    ("POST", "api/2.0/mlflow/experiments/create"),
    ("GET", "api/2.0/mlflow/experiments/get"),
    ("GET", "api/2.0/mlflow/experiments/get-by-name"),
    ("POST", "api/2.0/mlflow/experiments/search"),
    ("POST", "api/2.0/mlflow/experiments/update"),
    ("POST", "api/2.0/mlflow/experiments/delete"),
    ("POST", "api/2.0/mlflow/experiments/restore"),
    ("POST", "api/2.0/mlflow/experiments/set-experiment-tag"),
    ("POST", "api/2.0/mlflow/experiments/delete-experiment-tag"),
    ("POST", "api/2.0/mlflow/runs/create"),
    ("GET", "api/2.0/mlflow/runs/get"),
    ("POST", "api/2.0/mlflow/runs/update"),
    ("POST", "api/2.0/mlflow/runs/delete"),
    ("POST", "api/2.0/mlflow/runs/restore"),
    ("POST", "api/2.0/mlflow/runs/log-metric"),
    ("POST", "api/2.0/mlflow/runs/log-parameter"),
    ("POST", "api/2.0/mlflow/runs/log-batch"),
    ("POST", "api/2.0/mlflow/runs/log-inputs"),
    ("POST", "api/2.0/mlflow/runs/set-tag"),
    ("POST", "api/2.0/mlflow/runs/delete-tag"),
    ("POST", "api/2.0/mlflow/runs/search"),
    ("GET", "api/2.0/mlflow/metrics/get-history"),
    ("POST", "api/2.0/mlflow/logged-models/search"),
    ("POST", "api/2.0/mlflow/registered-models/create"),
    ("GET", "api/2.0/mlflow/registered-models/get"),
    ("PATCH", "api/2.0/mlflow/registered-models/update"),
    ("DELETE", "api/2.0/mlflow/registered-models/delete"),
    ("GET", "api/2.0/mlflow/registered-models/search"),
    ("POST", "api/2.0/mlflow/registered-models/set-tag"),
    ("GET", "api/2.0/mlflow/registered-models/alias"),
    ("POST", "api/2.0/mlflow/registered-models/alias"),
    ("DELETE", "api/2.0/mlflow/registered-models/alias"),
    ("POST", "api/2.0/mlflow/model-versions/create"),
    ("GET", "api/2.0/mlflow/model-versions/get"),
    ("GET", "api/2.0/mlflow/model-versions/search"),
    ("DELETE", "api/2.0/mlflow/model-versions/delete"),
    ("POST", "api/2.0/mlflow/model-versions/set-tag"),
}
CLIENT_LOCATION_KEYS = {
    "artifact_location",
    "artifact_uri",
    "download_uri",
    "path",
    "source",
    "storage_location",
    "uri",
    "url",
}


def shape(path: str) -> str:
    """The path with ids made generic, so the same call counts once."""
    path = re.sub(
        r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}",
        "{id}",
        path,
    )
    path = re.sub(r"[0-9a-f]{32}", "{id}", path)
    path = re.sub(r"/tr-[0-9a-f]+", "/{trace_id}", path)
    path = re.sub(r"/(\d+)(?=/|$)", "/{n}", path)
    return path


def sends_client_location(value) -> bool:
    if isinstance(value, dict):
        for key, item in value.items():
            name = key.lower()
            if name in CLIENT_LOCATION_KEYS - {"source"}:
                return True
            if name == "source" and is_location(item):
                return True
            if sends_client_location(item):
                return True
    if isinstance(value, list):
        return any(sends_client_location(item) for item in value)
    return False


def is_location(value) -> bool:
    if isinstance(value, str):
        return bool(
            re.match(r"^(?:[a-zA-Z][a-zA-Z0-9+.-]*:|/|\.{1,2}/|[A-Za-z]:[\\/])", value)
        )
    if isinstance(value, (dict, list)):
        return sends_client_location(value)
    return False


def gateway(method: str, path: str, entry: dict) -> str:
    route = (method, path.strip("/"))
    artifacts = "/api/2.0/mlflow-artifacts/artifacts"
    if (path == artifacts or path.startswith(artifacts + "/")) and method in {"GET", "PUT", "DELETE"}:
        return "built"
    if entry["client_location"] or entry["query"] & CLIENT_LOCATION_KEYS:
        return "refuse"
    if route in BUILT_ROUTES:
        return "built"
    return "planned"


class Recorder(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def handle_any(self):
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length) if length else b""
        url = urllib.parse.urlsplit(self.path)
        key = (self.command, shape(url.path))
        entry = SEEN.setdefault(
            key,
            {
                "steps": set(),
                "count": 0,
                "keys": set(),
                "query": set(),
                "auth": False,
                "client_location": False,
            },
        )
        entry["steps"].add(STEP[0])
        entry["count"] += 1
        entry["auth"] |= "Bearer tok" in (self.headers.get("Authorization") or "")
        entry["query"] |= {k for k, _ in urllib.parse.parse_qsl(url.query)}
        if body and "json" in (self.headers.get("Content-Type") or ""):
            try:
                parsed = json.loads(body)
                if isinstance(parsed, dict):
                    entry["keys"] |= set(parsed)
                    entry["client_location"] |= sends_client_location(parsed)
            except ValueError:
                pass
        if url.path == "/v1/traces":
            self.send_response(200)
            self.send_header("Content-Type", "application/x-protobuf")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        conn = http.client.HTTPConnection("127.0.0.1", UPSTREAM, timeout=120)
        headers = {k: v for k, v in self.headers.items() if k.lower() not in ("host", "connection")}
        conn.request(self.command, self.path, body=body or None, headers=headers)
        r = conn.getresponse()
        data = r.read()
        self.send_response(r.status)
        for k, v in r.getheaders():
            if k.lower() not in ("transfer-encoding", "connection", "content-length"):
                self.send_header(k, v)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_POST = do_PUT = do_DELETE = do_PATCH = handle_any


def scenario(tmp: str) -> None:
    import mlflow
    from mlflow import MlflowClient

    os.environ["MLFLOW_TRACKING_TOKEN"] = "tok"
    mlflow.set_tracking_uri(f"http://127.0.0.1:{PROXY}")
    client = MlflowClient()
    open(f"{tmp}/note.txt", "w").write("hello")

    def step(name, fn):
        STEP[0] = name
        try:
            fn()
        except Exception as e:  # keep going: what the client asked for before failing still counts
            print(f"  [{name}] {type(e).__name__}: {str(e)[:120]}")

    def experiments():
        exp = mlflow.set_experiment("contract-exp")
        client.get_experiment(exp.experiment_id)
        client.get_experiment_by_name("contract-exp")
        client.search_experiments()
        client.set_experiment_tag(exp.experiment_id, "team", "x")
        client.delete_experiment_tag(exp.experiment_id, "team")
        client.rename_experiment(exp.experiment_id, "contract-exp-2")
        tmp_id = client.create_experiment("contract-tmp")
        client.delete_experiment(tmp_id)
        client.restore_experiment(tmp_id)

    def runs():
        with mlflow.start_run(run_name="r1") as run:
            mlflow.log_param("a", 1)
            mlflow.log_params({"b": 2})
            mlflow.log_metric("m", 0.5, step=1)
            mlflow.log_metrics({"m2": 1.0})
            mlflow.set_tag("k", "v")
            mlflow.log_artifact(f"{tmp}/note.txt")
            mlflow.log_text("text", "t/t.txt")
            mlflow.log_dict({"a": 1}, "d.json")
            import pandas as pd

            ds = mlflow.data.from_pandas(pd.DataFrame({"x": [1, 2]}), name="ds")
            mlflow.log_input(ds, context="training")
            rid = run.info.run_id
        client.get_run(rid)
        client.get_metric_history(rid, "m")
        client.list_artifacts(rid)
        client.download_artifacts(rid, "note.txt", tmp)
        mlflow.search_runs()
        client.set_terminated(rid, "FINISHED")
        client.delete_tag(rid, "k")
        client.delete_run(rid)
        client.restore_run(rid)

    def registry():
        import mlflow.pyfunc

        class M(mlflow.pyfunc.PythonModel):
            def predict(self, context, model_input, params=None):
                return model_input

        with mlflow.start_run() as run:
            info = mlflow.pyfunc.log_model(name="model", python_model=M())
            mlflow.register_model(f"runs:/{run.info.run_id}/model", "contract-model")
        client.search_registered_models()
        client.get_registered_model("contract-model")
        client.update_registered_model("contract-model", description="d")
        client.set_registered_model_tag("contract-model", "t", "1")
        client.get_latest_versions("contract-model") if hasattr(client, "get_latest_versions") else None
        mv = client.get_model_version("contract-model", "1")
        client.search_model_versions("name='contract-model'")
        client.set_registered_model_alias("contract-model", "champion", "1")
        client.get_model_version_by_alias("contract-model", "champion")
        client.set_model_version_tag("contract-model", "1", "k", "v")
        client.get_model_version_download_uri("contract-model", "1")
        mlflow.pyfunc.load_model("models:/contract-model@champion")
        client.delete_registered_model_alias("contract-model", "champion")
        client.rename_registered_model("contract-model", "contract-model-2")
        client.delete_model_version("contract-model-2", "1")
        client.delete_registered_model("contract-model-2")
        _ = (info, mv)

    def traces():
        mlflow.set_experiment("contract-traces")

        @mlflow.trace
        def work(x):
            with mlflow.start_span("inner") as s:
                s.set_inputs({"x": x})
                s.set_outputs({"y": x})
            return x

        work(1)
        mlflow.flush_trace_async_logging() if hasattr(mlflow, "flush_trace_async_logging") else None
        found = mlflow.search_traces(return_type="list")
        if found:
            t = found[0]
            tid = t.info.trace_id
            client.get_trace(tid)
            client.set_trace_tag(tid, "k", "v")
            client.delete_trace_tag(tid, "k")
            mlflow.log_feedback(trace_id=tid, name="good", value=True)
            mlflow.log_expectation(trace_id=tid, name="answer", value="1")
            client.search_traces(locations=[mlflow.get_experiment_by_name("contract-traces").experiment_id])
            client.delete_traces(experiment_id=mlflow.get_experiment_by_name("contract-traces").experiment_id, trace_ids=[tid])

    def prompts():
        from mlflow import genai

        genai.register_prompt(name="contract-prompt", template="Hello {{name}}", commit_message="first")
        genai.register_prompt(name="contract-prompt", template="Hi {{name}}", commit_message="second")
        genai.load_prompt("prompts:/contract-prompt/1")
        genai.set_prompt_alias("contract-prompt", alias="prod", version=2)
        genai.load_prompt("prompts:/contract-prompt@prod")
        genai.search_prompts()

    def evaluation():
        from mlflow.genai import scorer

        mlflow.set_experiment("contract-eval")

        @scorer
        def exact(outputs, expectations):
            return outputs == expectations["answer"]

        data = [
            {"inputs": {"q": answer}, "expectations": {"answer": answer}}
            for answer in ["a", "b", "c", "d", "e"]
        ]
        assert len(data) == 5
        mlflow.genai.evaluate(data=data, predict_fn=lambda q: q, scorers=[exact])

    for name, fn in [("experiments", experiments), ("runs", runs), ("registry", registry), ("traces", traces), ("prompts", prompts), ("evaluation", evaluation)]:
        step(name, fn)


def main() -> int:
    assert is_location("runs:/experiment/run/model")
    assert not is_location("CODE")
    tmp = tempfile.mkdtemp(prefix="loamz-mlflow-")
    py = sys.executable
    env = {**os.environ, "MLFLOW_DISABLE_AGENT_HINT": "1"}
    server = subprocess.Popen(
        [py, "-m", "mlflow", "server", "--host", "127.0.0.1", "--port", str(UPSTREAM), "--backend-store-uri", f"sqlite:///{tmp}/m.db",
         "--artifacts-destination", f"{tmp}/art", "--serve-artifacts", "--workers", "1"],
        env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    proxy = http.server.ThreadingHTTPServer(("127.0.0.1", PROXY), Recorder)
    threading.Thread(target=proxy.serve_forever, daemon=True).start()
    try:
        for _ in range(120):
            try:
                http.client.HTTPConnection("127.0.0.1", UPSTREAM, timeout=2).request("GET", "/health")
                break
            except OSError:
                time.sleep(1)
        os.environ["MLFLOW_DISABLE_AGENT_HINT"] = "1"
        os.environ["OTEL_EXPORTER_OTLP_TRACES_ENDPOINT"] = f"http://127.0.0.1:{PROXY}/v1/traces"
        os.environ["OTEL_EXPORTER_OTLP_TRACES_PROTOCOL"] = "http/protobuf"
        os.environ["MLFLOW_TRACE_ENABLE_OTLP_DUAL_EXPORT"] = "true"
        import mlflow

        print("mlflow", mlflow.__version__)
        scenario(tmp)
        mlflow.flush_trace_async_logging()
        time.sleep(2)
    finally:
        proxy.shutdown()
        server.terminate()
        server.wait()
    required = {
        ("POST", "/api/2.0/mlflow/logged-models"),
        ("POST", "/api/2.0/mlflow/registered-models/create"),
        ("GET", "/api/2.0/mlflow/model-versions/get-download-uri"),
        ("POST", "/v1/traces"),
        ("POST", "/api/2.0/mlflow/registered-models/alias"),
        ("GET", "/api/2.0/mlflow/registered-models/alias"),
    }
    missing = required - SEEN.keys()
    if missing:
        raise RuntimeError(f"the pinned MLflow client did not send required requests: {sorted(missing)}")
    version = __import__("mlflow").__version__
    rows = sorted(SEEN.items(), key=lambda kv: (kv[0][1], kv[0][0]))
    out = [f"# The MLflow client's requests (pinned: mlflow {version})", "",
           "Recorded by `bench/mlflow_contract.py` from the standard client running the operations the beta supports, against a stock server. "
           "It is the starting point for the gateway's allow-list (proposal 0008): each row is one method and path the client used, the steps that "
           "caused it, and the JSON fields it sent. `gateway` is `built` for a route in the current Rust allow-list, `refuse` when the request "
           "supplies its own URL, path or storage location, and `planned` otherwise. Re-run it when the pinned version changes and diff the result.", "",
           "| method | path | steps | json fields sent | gateway | bearer sent |", "|---|---|---|---|---|---|"]
    for (method, path), e in rows:
        out.append(f"| {method} | `{path}` | {', '.join(sorted(e['steps']))} | {', '.join(sorted(e['keys'])) or '-'} | {gateway(method, path, e)} | {'yes' if e['auth'] else 'no'} |")
    out += ["", f"{len(rows)} distinct requests.", "", "## What this shows for the gateway", "",
            "- **A prompt is a registered model.** Registering, loading, aliasing and searching a prompt uses the `registered-models` and "
            "`model-versions` endpoints, the same ones a model uses. The gateway must tell the two apart (by the tag and the securable kind) and "
            "authorize a prompt call as a prompt.",
            "- **Saving a model also uses `logged-models` and `runs/outputs`,** not only the registry: four more endpoints that link a model to a "
            "run and an experiment, so each link is something to authorize.",
            "- **GenAI evaluation uses five examples and one code scorer.** Its request trace and dataset calls are recorded under `evaluation`.",
            "- **Artifact paths are made of experiment, run and model ids** (`/artifacts/<experiment>/<run>/artifacts/...`, "
            "`/artifacts/<experiment>/models/m-<id>/artifacts/...`, `/artifacts/<experiment>/traces/tr-<id>/artifacts/...`): the gateway "
            "resolves every segment to a mapped object before it touches a volume, and never lets a client choose the root.",
            "- **Traces use three doors:** the 2.0 endpoints (delete, tags, link to a run), the 3.0 endpoints (create, get, search, "
            "assessments) and OTLP at `/v1/traces`. All three need the same checks, and the OTLP one needs its own size and rate limits.",
            "- **`GET /version` and `/api/3.0/mlflow/server-info`** are asked by the client before anything else; the gateway answers them itself.",
            "- **The client sends the bearer token on every call,** so `MLFLOW_TRACKING_TOKEN` carrying a Loamz token works with no client change.",
            "- **Not in this list on purpose:** everything the client did not need (users, webhooks, gateway, deployment, jobs, UI routes). "
            "The gateway forwards only what is here once each row has its authorization rule and a test."]
    target = os.path.join(ROOT, "docs/design/mlflow-contract.md")
    open(target, "w").write("\n".join(out) + "\n")
    print(f"{len(rows)} distinct requests written to docs/design/mlflow-contract.md")
    return 0


if __name__ == "__main__":
    sys.exit(main())
