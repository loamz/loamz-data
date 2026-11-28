#!/usr/bin/env python3
"""Skills & MCP servers smoke test against an isolated Loamz Data server + real MLflow 3.18.

Run via: scripts/mlflow-registries-smoke.sh
"""
import json, os, subprocess, sys, tempfile, urllib.error, urllib.request

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
api = sys.argv[1].rstrip("/")
os.environ.setdefault("MLFLOW_DISABLE_AGENT_HINT", "1")

import mlflow  # noqa: E402
from mlflow.exceptions import MlflowException  # noqa: E402


def check(ok, what, detail=""):
    print(("PASS  " if ok else "FAIL  ") + what + (f"  ({detail})" if detail and not ok else ""), flush=True)
    if not ok:
        sys.exit(1)


def token(who):
    return subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), who], text=True).strip()


def jcall(method, path, tok, body=None, want=(200, 201, 202, 204)):
    req = urllib.request.Request(
        api + path,
        data=json.dumps(body).encode() if body is not None else None,
        method=method,
        headers={"Authorization": "Bearer " + tok, **({"Content-Type": "application/json"} if body is not None else {})},
    )
    try:
        with urllib.request.urlopen(req, timeout=60) as r:
            raw = r.read()
            if r.status not in want:
                sys.exit(f"{method} {path} -> {r.status}: {raw[:300]!r}")
            return json.loads(raw) if raw else None
    except urllib.error.HTTPError as e:
        raw = e.read()
        if e.code in want:
            return json.loads(raw) if raw else None
        sys.exit(f"{method} {path} -> {e.code}: {raw[:300]!r}")


ana, bob = token("ana"), token("bob")
me = jcall("GET", "/api/v1/me", ana)
org = next(o["id"] for o in me["orgs"] if o["alias"] == "acme")
jcall("POST", f"/api/v1/orgs/{org}/account", ana, {}, want=(200, 201, 409))
jcall("POST", f"/api/v1/orgs/{org}/workspaces", ana, {"name": "Main"}, want=(200, 201, 409))
ws = next(w["id"] for w in jcall("GET", f"/api/v1/orgs/{org}/workspaces", ana)["items"] if w["name"] == "Main")
S = f"/api/v1/workspaces/{ws}"
bob_id = jcall("GET", "/api/v1/me", bob)["subject"]
jcall("PUT", f"{S}/members", ana, {"principal": bob_id if bob_id.startswith("user:") else f"user:{bob_id}", "role": "user"}, want=(200, 204))
cat_id = jcall("POST", f"{S}/securables", ana, {"kind": "catalog", "parent_id": "", "name": "main"}, want=(200, 201))["id"]
jcall("POST", f"{S}/securables", ana, {"kind": "schema", "parent_id": cat_id, "name": "default"}, want=(200, 201))

mlflow.set_tracking_uri(f"{api}/api/v1/workspaces/{ws}/mlflow")
os.environ["MLFLOW_TRACKING_TOKEN"] = ana

# 1. Register and pull a skill as ana
with tempfile.TemporaryDirectory() as tmp:
    src_dir = os.path.join(tmp, "src")
    os.makedirs(src_dir)
    with open(os.path.join(src_dir, "SKILL.md"), "w") as f:
        f.write("---\nname: helper\ndescription: smoke skill\n---\nHello from skill\n")
    sv = mlflow.genai.register_skill(source=src_dir, name="helper", organization="main.default")
    check(sv.name == "helper" and sv.organization == "main.default", "ana registers skill")

    out_dir = os.path.join(tmp, "pulled")
    pulled = mlflow.genai.skills.pull_skill_version(sv, out_dir)
    check(os.path.exists(os.path.join(str(pulled), "SKILL.md")), "ana pulls skill")

# 2. Register an MCP server as ana and check Data MCP server
srv = mlflow.genai.register_mcp_server(
    server_json={"name": "main.default/tools_srv", "version": "1.0.0", "description": "smoke mcp"},
    status="active",
    tools=[],
)
check(srv.name == "main.default/tools_srv", "ana registers MCP server")
listed = mlflow.genai.search_mcp_servers()
check(any(s.name == "loamz.data/mcp" for s in listed), "Data MCP server appears in registry")

# 3. Verify bob sees neither until granted
os.environ["MLFLOW_TRACKING_TOKEN"] = bob
bob_skills = mlflow.genai.search_skills()
check(all(not (s.name == "helper" and s.organization == "main.default") for s in bob_skills), "bob does not see skill before grant")
bob_mcps = mlflow.genai.search_mcp_servers()
check(all(s.name != "main.default/tools_srv" for s in bob_mcps), "bob does not see MCP server before grant")
