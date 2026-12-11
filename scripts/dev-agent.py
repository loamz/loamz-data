#!/usr/bin/env python3
"""Gives the development stack a compute: one compute target in acme's workspace Main, its secret in .dev/agent.secret, from which
scripts/dev.sh starts an agent the next time. Needs the stack running; does nothing if the secret is already there."""
import json
import os
import subprocess
import sys
import urllib.request

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
API = os.environ.get("LOAMZ_API", "http://127.0.0.1:8020")
SECRET = os.path.join(ROOT, ".dev", "agent.secret")

if os.path.exists(SECRET):
    sys.exit(0)
token = subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), "ana"], text=True).strip().splitlines()[-1]


def call(method, path, body=None):
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(API + path, data=data, method=method, headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=30) as response:
        return json.loads(response.read())


me = call("GET", "/api/v1/me")
workspace = next(w["id"] for w in me["workspaces"] if w["org_alias"] == "acme" and w["name"] == "Main")
target = call("POST", f"/api/v1/workspaces/{workspace}/compute/targets", {"name": "this-machine", "max_memory_mb": 2048, "max_cpu_millis": 1000})
with open(os.open(SECRET, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
    f.write(target["secret"])
print("the development stack has the compute this-machine")
