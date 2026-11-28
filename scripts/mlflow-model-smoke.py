#!/usr/bin/env python3
"""A model, end to end, through the gateway with the standard MLflow client (proposal 0017, brief cx-mlflow-models).

  scripts/mlflow-model-smoke.sh            starts its own server and MLflow, then runs this
  mlflow-venv/bin/python scripts/mlflow-model-smoke.py http://127.0.0.1:PORT      against a server that is already up

As ana: trains a small scikit-learn model, `mlflow.sklearn.log_model(..., registered_model_name="nyc.main.fare_model")` (once inside a run, once
outside), loads `models:/nyc.main.fare_model/1` and `@champion` with `mlflow.pyfunc.load_model` and checks the predictions are the trained model's.
As bob, who was given nothing: the same calls answer "not found". Then a serving run asks for the model's files the way the runner does, with its
own secret: the version is fixed at the first call, and the bytes are what was logged. Last, when a runner is given (LOAMZ_SMOKE_RUNNER,
LOAMZ_RUNSC, LOAMZ_ROOTFS, LOAMZ_SERVING_ROOTFS, LOAMZ_WORK, as the .sh sets them), a real runner serves version 1 in gVisor: it is scored
through `/invocations`, bob is told nothing, and it is stopped.
Needs the dev containers and `deploy/dev/seed.py` (people in Keycloak). Prints one line per check; exits 1 at the first that fails."""
import atexit, json, os, signal, subprocess, sys, time, urllib.error, urllib.request

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
api = sys.argv[1].rstrip("/")
os.environ.setdefault("MLFLOW_DISABLE_AGENT_HINT", "1")
os.environ["MLFLOW_ENABLE_ASYNC_LOGGING"] = "false"

import numpy as np  # noqa: E402
import mlflow  # noqa: E402
from mlflow.exceptions import MlflowException  # noqa: E402
from sklearn.linear_model import LinearRegression  # noqa: E402

MODEL = "nyc.main.fare_model"
EXPERIMENT = "nyc.main.fare_experiment"


def check(ok, what, detail=""):
    print(("PASS  " if ok else "FAIL  ") + what + (f"  ({detail})" if detail and not ok else ""), flush=True)
    if not ok:
        sys.exit(1)


def token(who):
    return subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), who], text=True).strip()


def call(method, path, tok, body=None, ok=(200, 201, 202, 204)):
    req = urllib.request.Request(
        api + path, data=json.dumps(body).encode() if body is not None else None, method=method,
        headers={"Authorization": "Bearer " + tok, **({"Content-Type": "application/json"} if body is not None else {})})
    try:
        with urllib.request.urlopen(req, timeout=120) as r:
            raw = r.read()
            return r.status, raw
    except urllib.error.HTTPError as e:
        if e.code in ok:
            return e.code, e.read()
        return e.code, e.read()


def start_runner(secret):
    """The real compute agent, holding only this secret; it is stopped, with its sandboxes, however this script ends."""
    work = os.environ["LOAMZ_WORK"]
    os.makedirs(work, exist_ok=True)
    secret_file = os.path.join(work, "agent.secret")
    with open(os.open(secret_file, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
        f.write(secret)
    log = open(os.path.join(work, "agent.log"), "w")
    env = {**os.environ, "LOAMZ_DATA_URL": api, "LOAMZ_AGENT_SECRET_FILE": secret_file, "LOAMZ_PLATFORM": os.environ.get("LOAMZ_PLATFORM", "ptrace")}
    env.pop("MLFLOW_TRACKING_TOKEN", None)
    runner = subprocess.Popen([os.environ["LOAMZ_SMOKE_RUNNER"], "agent"], env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)

    def end():
        if runner.poll() is None:
            os.killpg(runner.pid, signal.SIGTERM)
            try:
                runner.wait(10)
            except subprocess.TimeoutExpired:
                os.killpg(runner.pid, signal.SIGKILL)

    atexit.register(end)
    return runner, os.path.join(work, "agent.log")


def jcall(method, path, tok, body=None, want=(200, 201, 202, 204)):
    status, raw = call(method, path, tok, body)
    if status not in want:
        sys.exit(f"{method} {path} -> {status}: {raw[:300]!r}")
    return json.loads(raw) if raw else None


ana, bob = token("ana"), token("bob")
me = jcall("GET", "/api/v1/me", ana)
org = next(o["id"] for o in me["orgs"] if o["alias"] == "acme")
call("POST", f"/api/v1/orgs/{org}/account", ana, {})
call("POST", f"/api/v1/orgs/{org}/workspaces", ana, {"name": "Main"})
ws = next(w["id"] for w in jcall("GET", f"/api/v1/orgs/{org}/workspaces", ana)["items"] if w["name"] == "Main")
S = f"/api/v1/workspaces/{ws}"
bob_id = jcall("GET", "/api/v1/me", bob)["subject"]
call("PUT", f"{S}/members", ana, {"principal": bob_id if bob_id.startswith("user:") else f"user:{bob_id}", "role": "user"})
catalog = jcall("POST", f"{S}/securables", ana, {"kind": "catalog", "parent_id": "", "name": "nyc"}, want=(201,))["id"]
jcall("POST", f"{S}/securables", ana, {"kind": "schema", "parent_id": catalog, "name": "main"}, want=(201,))

tracking = f"{api}{S}/mlflow"
mlflow.set_tracking_uri(tracking)


def as_person(tok):
    os.environ["MLFLOW_TRACKING_TOKEN"] = tok


# ---- ana trains and logs ---------------------------------------------------------------------------------------------------------------------
as_person(ana)
rng = np.random.default_rng(7)
X = rng.uniform(0.5, 20.0, size=(200, 2))
y = 2.5 + 2.1 * X[:, 0] + 0.35 * X[:, 1]
model = LinearRegression().fit(X, y)
mlflow.set_experiment(EXPERIMENT)
with mlflow.start_run() as run:
    mlflow.log_param("fit_intercept", True)
    mlflow.log_metric("r2", float(model.score(X, y)))
    info = mlflow.sklearn.log_model(model, name="model", registered_model_name=MODEL, input_example=X[:2])
check(info.registered_model_version == "1", "log_model inside a run registers version 1 of " + MODEL, str(info.registered_model_version))
logged_id = info.model_id
check(logged_id.startswith("m-"), "the version's source is a logged model " + logged_id)
second = mlflow.sklearn.log_model(model, name="again", registered_model_name=MODEL)
check(second.registered_model_version == "2", "log_model outside a run registers version 2")

client = mlflow.MlflowClient()
version = client.get_model_version(MODEL, "1")
check(version.source == f"models:/{logged_id}", "the version points at its logged model", version.source)
check(client.get_model_version_download_uri(MODEL, "1") == f"models:/{logged_id}", "get-download-uri answers models:/<m-id>")
check(client.get_logged_model(logged_id).status == "READY", "the logged model is READY")
client.set_registered_model_alias(MODEL, "champion", "1")

# ---- ana loads it and gets the same answers --------------------------------------------------------------------------------------------------
probe = X[:5]
want = model.predict(probe)
for uri in (f"models:/{MODEL}/1", f"models:/{MODEL}@champion", f"models:/{MODEL}/2"):
    loaded = mlflow.pyfunc.load_model(uri)
    got = np.asarray(loaded.predict(probe)).ravel()
    check(np.allclose(got, want), "pyfunc.load_model(" + uri + ").predict matches the trained model")

experiment_id = client.get_logged_model(logged_id).experiment_id

# ---- bob was given nothing: it is not there --------------------------------------------------------------------------------------------------
as_person(bob)
for what, fn in (
    ("load_model models:/…/1", lambda: mlflow.pyfunc.load_model(f"models:/{MODEL}/1")),
    ("get the registered model", lambda: mlflow.MlflowClient().get_registered_model(MODEL)),
    ("get the logged model", lambda: mlflow.MlflowClient().get_logged_model(logged_id)),
    ("log a model into the experiment", lambda: mlflow.sklearn.log_model(model, name="x", registered_model_name=MODEL)),
):
    try:
        fn()
        check(False, "bob: " + what + " answers not found")
    except MlflowException as e:
        check(e.error_code == "RESOURCE_DOES_NOT_EXIST", "bob: " + what + " answers not found", f"{e.error_code}: {e}")
status, _ = call("GET", f"{S}/mlflow/api/2.0/mlflow-artifacts/artifacts/{experiment_id}/models/{logged_id}/artifacts/MLmodel", bob)
check(status == 404, "bob: a file of the model answers 404", str(status))
as_person(ana)

# ---- a serving run reads the files of one version --------------------------------------------------------------------------------------------
target = jcall("POST", f"{S}/compute/targets", ana, {"name": "model worker", "max_memory_mb": 1024, "max_cpu_millis": 1000}, want=(201,))
secret = target["secret"]
jcall("POST", f"{S}/securables", ana, {"kind": "endpoint", "parent_id": next(
    i["id"] for i in jcall("GET", f"{S}/securables?parent_id={catalog}", ana)["items"] if i["name"] == "main"), "name": "fare_api",
    "definition": {"model": MODEL, "alias": "champion", "compute": "model worker", "idle_minutes": 1}}, want=(201,))
endpoint = next(i["id"] for i in jcall("GET", f"{S}/serving", ana)["items"])
call("POST", "/api/v1/agent/lease?wait_s=0", secret)  # the agent is seen, so the endpoint can start on it
jcall("POST", f"{S}/serving/{endpoint}/start", ana, {})
leased = None
for _ in range(10):
    status, raw = call("POST", "/api/v1/agent/lease?wait_s=2", secret)
    if status == 200:
        leased = json.loads(raw)
        break
check(leased is not None and leased["run"]["kind"] == "serve", "the agent leases the serve run")
run_id = leased["run"]["id"]
listing = jcall("GET", f"/api/v1/agent/serve/{run_id}/files", secret)
check(listing["version"] == "1" and listing["logged_model"] == logged_id, "the run's version is fixed from the alias: 1", json.dumps(listing)[:200])
names = {f["path"] for f in listing["files"]}
check("MLmodel" in names and names & {"model.skops", "model.pkl"}, "the files are the model's: " + ", ".join(sorted(names)))
client.set_registered_model_alias(MODEL, "champion", "2")
check(jcall("GET", f"/api/v1/agent/serve/{run_id}/files", secret)["version"] == "1", "the alias moved to 2; this run still has 1")
downloaded = mlflow.artifacts.download_artifacts(f"models:/{MODEL}/1")
for entry in listing["files"]:
    status, got = call("GET", f"/api/v1/agent/serve/{run_id}/files/{entry['path']}", secret)
    with open(os.path.join(downloaded, entry["path"]), "rb") as f:
        same = f.read()
    check(status == 200 and got == same and len(got) == entry["size"], f"{entry['path']}: the run reads the bytes ana downloads ({entry['size']})", str(status))
check(call("GET", f"/api/v1/agent/serve/{run_id}/files/../MLmodel", secret)[0] == 404, "a path out of the folder is not there")
check(call("GET", f"/api/v1/agent/serve/{run_id}/files", bob)[0] == 401, "a person's token is not an agent")

# ---- a real runner serves it -----------------------------------------------------------------------------------------------------------------
if not os.environ.get("LOAMZ_SMOKE_RUNNER"):
    print("SKIP  serving with a real runner: no LOAMZ_SMOKE_RUNNER (scripts/mlflow-model-smoke.sh sets it when the serving image is built)")
    print("mlflow model smoke: all checks passed, the runner path was skipped")
    sys.exit(0)
jcall("POST", f"{S}/serving/{endpoint}/stop", ana, {})
machine = jcall("POST", f"{S}/compute/targets", ana, {"name": "serving machine", "max_memory_mb": 2048, "max_cpu_millis": 2000}, want=(201,))
runner, runner_log = start_runner(machine["secret"])
schema = next(i["id"] for i in jcall("GET", f"{S}/securables?parent_id={catalog}", ana)["items"] if i["name"] == "main")
live = jcall("POST", f"{S}/securables", ana, {"kind": "endpoint", "parent_id": schema, "name": "fare_live", "definition": {
    "model": MODEL, "version": "1", "compute": "serving machine", "memory_mb": 2048, "cpu_millis": 2000, "idle_minutes": 5}}, want=(201,))["id"]
for _ in range(50):  # the server places a run only on a machine it has heard from
    status, raw = call("POST", f"{S}/serving/{live}/start", ana, {})
    if status == 200 or runner.poll() is not None:
        break
    time.sleep(0.2)
check(status == 200, "the endpoint starts on the runner's machine", f"{status} {raw[:200]!r}")


def fail_with_log(what, detail):
    with open(runner_log) as f:
        print("---- runner log ----\n" + f.read()[-3000:])
    check(False, what, detail)


body = {"inputs": probe.tolist()}
began = time.time()
while True:
    status, raw = call("POST", f"{S}/serving/{live}/invocations", ana, body)
    if status != 503 or time.time() - began > 180 or runner.poll() is not None:
        break
    time.sleep(2)
if status != 200:
    fail_with_log("/invocations answers 200", f"{status} {raw[:600]!r}")
predicted = np.asarray(json.loads(raw)["predictions"]).ravel()
check(np.allclose(predicted, want), f"/invocations answers the trained model's predictions (first answer after {time.time() - began:.0f} s)", str(predicted))
state = jcall("GET", f"{S}/serving/{live}", ana)
check(state["state"] == "ready" and state["served_version"] == "1", "the endpoint is ready and says it serves version 1", json.dumps(state)[:300])
check(call("POST", f"{S}/serving/{live}/invocations", bob, body)[0] == 404, "bob: /invocations answers 404")
check(call("GET", f"{S}/serving/{live}", bob)[0] == 404, "bob: the endpoint answers 404")
jcall("POST", f"{S}/serving/{live}/stop", ana, {})
work = os.environ["LOAMZ_WORK"]


def left():
    """Folders of runs the agent still holds (its own gVisor state folder aside)."""
    return [n for n in os.listdir(work) if os.path.isdir(os.path.join(work, n)) and n != "runsc-state"]


for _ in range(300):
    if jcall("GET", f"{S}/serving/{live}", ana)["state"] == "stopped" and not left() and subprocess.run(["pgrep", "-f", "runsc.*" + work], capture_output=True).returncode != 0:
        break
    time.sleep(0.2)
sandboxes = subprocess.run(["pgrep", "-af", "runsc.*" + work], capture_output=True, text=True).stdout
if left() or sandboxes:
    fail_with_log("stop ends the sandbox and removes the model's folder", f"{left()} {sandboxes}")
check(jcall("GET", f"{S}/serving/{live}", ana)["state"] == "stopped", "stop ends the run, its sandbox and the model's folder")
print("mlflow model smoke: all checks passed")
