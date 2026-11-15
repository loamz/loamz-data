"""The spike of proposal 0015: MLflow's AI Gateway under Loamz's access control, driven the way the Data server's door drives it (a signed identity per
person, a workspace header). Run it through scripts/gateway-spike.sh, which starts MLflow and a fake model provider.
  python gateway_spike.py <mlflow port> <provider port> <mlflow folder>"""
import json, os, sqlite3, sys, urllib.error, urllib.request

port, provider_port, folder = sys.argv[1], sys.argv[2], sys.argv[3]
os.environ["LOAMZ_DOOR_KEY_FILE"] = os.path.join(folder, "door.key")
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "deploy", "mlflow"))
import loamz_auth  # noqa: E402

BASE = f"http://127.0.0.1:{port}/mlflow-ui"
KEY = "sk-spike-provider-key-0123456789"
failed = []


def call(person, method, path, body=None, ws=None):
    headers = {"X-Loamz-Identity": loamz_auth.sign(person), "Content-Type": "application/json"}
    if ws:
        headers["X-MLFLOW-WORKSPACE"] = ws
    req = urllib.request.Request(BASE + path, method=method, headers=headers, data=json.dumps(body).encode() if body is not None else None)
    try:
        with urllib.request.urlopen(req, timeout=60) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw[:1] in (b"{", b"[") else raw.decode())
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, json.loads(raw)
        except ValueError:
            return e.code, raw.decode()[:200]


def check(name, ok, detail=""):
    print(("ok   " if ok else "FAIL ") + name + (f": {detail}" if detail and not ok else ""))
    if not ok:
        failed.append(name)


API = "/api/3.0/mlflow"
SVC = "loamz-data"
for ws in ("w1", "w2"):
    call(SVC, "POST", f"{API}/workspaces", {"name": ws})


def role_for(ws, person, admin=False):
    name = f"loamz:{person}"
    _, made = call(SVC, "POST", f"{API}/roles/create", {"workspace": ws, "name": name})
    role = (made or {}).get("role", {}).get("id")
    if role is None:
        _, listed = call(SVC, "GET", f"{API}/roles/list?workspace={ws}")
        role = next(r["id"] for r in listed["roles"] if r["name"] == name)
    call(SVC, "POST", f"{API}/roles/assign", {"username": person, "role_id": role})
    if admin:
        _, listed = call(SVC, "GET", f"{API}/roles/list?workspace={ws}")
        adm = next(r["id"] for r in listed["roles"] if r["name"] == "admin")
        call(SVC, "POST", f"{API}/roles/assign", {"username": person, "role_id": adm})
    return role


# ana: admin of w1. bob: member of w1 with nothing. carol: admin of w2.
call("ana", "GET", f"{API}/gateway/endpoints/list", ws="w1")
call("bob", "GET", f"{API}/gateway/endpoints/list", ws="w1")
call("carol", "GET", f"{API}/gateway/endpoints/list", ws="w2")
role_for("w1", "ana", admin=True)
bob_role = role_for("w1", "bob")
role_for("w2", "carol", admin=True)

s, secret = call("ana", "POST", f"{API}/gateway/secrets/create", {"secret_name": "openai-main", "secret_value": {"api_key": KEY}, "provider": "openai", "auth_config": {"api_base": f"https://localhost:{provider_port}/v1"}}, ws="w1")
check("an admin creates a provider key", s == 200, f"{s} {secret}")
secret_id = secret["secret"]["secret_id"] if s == 200 else ""
s, md = call("ana", "POST", f"{API}/gateway/model-definitions/create", {"name": "gpt-fake", "secret_id": secret_id, "provider": "openai", "model_name": "gpt-4o-mini"}, ws="w1")
check("an admin creates a model definition", s == 200, f"{s} {md}")
md_id = md["model_definition"]["model_definition_id"] if s == 200 else ""
s, ep = call("ana", "POST", f"{API}/gateway/endpoints/create", {"name": "chat", "model_configs": [{"model_definition_id": md_id, "linkage_type": "PRIMARY", "weight": 1.0}]}, ws="w1")
check("an admin creates an endpoint", s == 200, f"{s} {ep}")
ep_id = ep["endpoint"]["endpoint_id"] if s == 200 else ""

# A member with no grant: sees nothing and may do nothing.
s, listed = call("bob", "GET", f"{API}/gateway/endpoints/list", ws="w1")
check("a member with no grant sees no endpoints", s in (200, 403, 404) and not (listed.get("endpoints") if isinstance(listed, dict) else None), f"{s} {listed}")
s, _ = call("bob", "POST", f"{API}/gateway/secrets/create", {"secret_name": "mine", "secret_value": {"api_key": "x" * 20}, "provider": "openai"}, ws="w1")
check("a member cannot create a provider key", s in (401, 403, 404), str(s))
chat = {"model": "chat", "messages": [{"role": "user", "content": "hello"}]}
s, out = call("bob", "POST", "/gateway/mlflow/v1/chat/completions", chat, ws="w1")
check("a member with no grant cannot call the endpoint", s in (401, 403, 404), f"{s} {out}")
s, out = call("ana", "POST", "/gateway/mlflow/v1/chat/completions", chat, ws="w1")
check("an admin calls the endpoint and the answer comes from the provider", s == 200 and "fake answer" in json.dumps(out), f"{s} {out}")

# Grant USE on the endpoint to bob's role, as the Data server's sync would.
s, g = call(SVC, "POST", f"{API}/roles/permissions/add", {"role_id": bob_role, "resource_type": "gateway_endpoint", "resource_pattern": ep_id, "permission": "USE"})
check("USE on one endpoint can be granted to a role", s == 200, f"{s} {g}")
s, out = call("bob", "POST", "/gateway/mlflow/v1/chat/completions", chat, ws="w1")
check("after the grant the member can call it", s == 200, f"{s} {out}")
s, listed = call("bob", "GET", f"{API}/gateway/endpoints/list", ws="w1")
names = [e.get("name") for e in (listed.get("endpoints", []) if isinstance(listed, dict) else [])]
check("and sees that endpoint and only it", names == ["chat"], f"{s} {names}")
s, _ = call("bob", "POST", f"{API}/gateway/endpoints/create", {"name": "mine", "model_configs": [{"model_definition_id": md_id, "linkage_type": "PRIMARY", "weight": 1.0}]}, ws="w1")
check("USE does not let the member create endpoints", s in (401, 403, 404), str(s))

# Another workspace sees none of it.
s, listed = call("carol", "GET", f"{API}/gateway/endpoints/list", ws="w2")
check("another workspace has no endpoints", not (listed.get("endpoints") if isinstance(listed, dict) else None), f"{s} {listed}")
s, out = call("carol", "POST", "/gateway/mlflow/v1/chat/completions", chat, ws="w2")
check("another workspace cannot call this one's endpoint", s in (401, 403, 404, 400), f"{s} {out}")

# The provider key is not in the database in the clear.
db = open(os.path.join(folder, "mlflow.db"), "rb").read()
check("the provider key is not readable from MLflow's database", KEY.encode() not in db)

# Traces: every call left one, in the endpoint's experiment.
exp_id = str(ep["endpoint"].get("experiment_id", "")) if ep_id else ""
check("the endpoint has an experiment for its traces", bool(exp_id), str(ep))
import time
for _ in range(10):  # traces are written after the answer is sent
    s, found = call("ana", "POST", f"{API}/traces/search", {"locations": [{"type": "MLFLOW_EXPERIMENT", "mlflow_experiment": {"experiment_id": exp_id}}], "max_results": 20}, ws="w1")
    if (found or {}).get("traces"):
        break
    time.sleep(1)
check("calls leave traces in the endpoint's experiment", s == 200 and bool((found or {}).get("traces")), f"{s} {str(found)[:200]}")

# Budget: a workspace budget of a tiny amount refuses further calls.
s, b = call(SVC, "POST", f"{API}/gateway/budgets/create", {"budget_unit": "USD", "budget_amount": 0.0000001, "duration": {"unit": "DAYS", "value": 1}, "target_scope": "WORKSPACE", "budget_action": "REJECT"}, ws="w1")
check("a workspace budget can be made (by the service: MLflow keeps budget writes for its global admin)", s == 200, f"{s} {b}")
for _ in range(3):
    s, out = call("ana", "POST", "/gateway/mlflow/v1/chat/completions", chat, ws="w1")
check("past the budget the call is refused", s in (402, 429, 403), f"{s} {str(out)[:200]}")
print("FAILED: " + ", ".join(failed) if failed else "all checks held")
sys.exit(1 if failed else 0)
