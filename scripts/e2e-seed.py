#!/usr/bin/env python3
"""Seeds a fresh server for the browser end-to-end test, through the real API, as ana (an account admin of acme):
the account, the workspace Main, the catalog nyc with the schema main and the Iceberg table trips (300 rows, written the way any Iceberg
client does it: scripts/iceberg_seed.py, run by uv), and one compute target whose secret goes to <run dir>/agent.secret for the runner.
  scripts/e2e-seed.py http://127.0.0.1:PORT <run dir>
Needs the dev containers up and deploy/dev/seed.py run (it signs in as ana from .dev/accounts.json)."""
import json, os, subprocess, sys, urllib.error, urllib.request

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
SEED = ["uv", "run", "--quiet", "--script", os.path.join(ROOT, "scripts/iceberg_seed.py")]
api, run_dir = sys.argv[1], sys.argv[2]


def call(method, path, tok, body=None, ok=(200, 201, 202, 204)):
    req = urllib.request.Request(api + path, data=json.dumps(body).encode() if body is not None else None, method=method,
                                 headers={"Authorization": "Bearer " + tok, **({"Content-Type": "application/json"} if body is not None else {})})
    try:
        with urllib.request.urlopen(req, timeout=120) as r:
            raw = r.read()
            return r.status, json.loads(raw) if raw else None
    except urllib.error.HTTPError as e:
        if e.code in ok:
            return e.code, None
        sys.exit(f"{method} {path} -> {e.code}: {e.read()[:300]!r}")


ana = subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), "ana"], text=True).strip()
_, me = call("GET", "/api/v1/me", ana)
org = next(o["id"] for o in me["orgs"] if o["alias"] == "acme")
call("POST", f"/api/v1/orgs/{org}/account", ana, {}, ok=(201, 409))
call("POST", f"/api/v1/orgs/{org}/workspaces", ana, {"name": "Main"}, ok=(201, 409))
ws = next(w["id"] for w in call("GET", f"/api/v1/orgs/{org}/workspaces", ana)[1]["items"] if w["name"] == "Main")
with open(os.path.join(run_dir, "workspace.id"), "w") as f:
    f.write(ws)
S = f"/api/v1/workspaces/{ws}"
mk = lambda kind, parent, name: call("POST", f"{S}/securables", ana, {"kind": kind, "parent_id": parent, "name": name})[1]["id"]
catalog = mk("catalog", "", "nyc")
mk("schema", catalog, "main")
rows = [[i, f"2025-03-{3 + i % 7:02d} {i % 24:02d}:{i % 60:02d}:00", round(1.0 + (i % 17) * 0.7, 2), round(5.0 + (i % 23) * 1.3, 2)] for i in range(300)]
seed = subprocess.run([*SEED, f"{api}{S}/iceberg", "nyc", "main.trips",
                       "trip_id BIGINT, pickup_ts VARCHAR, distance DOUBLE, fare DOUBLE"],
                      input=json.dumps(rows), text=True, capture_output=True, env={**os.environ, "LZ_TOKEN": ana})
if seed.returncode:
    sys.exit("seeding nyc.main.trips failed: " + seed.stderr[-600:])
_, target = call("POST", f"{S}/compute/targets", ana, {"name": "this-machine", "max_memory_mb": 2048, "max_cpu_millis": 1000})
secret = os.path.join(run_dir, "agent.secret")
with open(os.open(secret, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
    f.write(target["secret"])
print(f"seeded workspace Main ({ws}): nyc.main.trips (300 rows) and the compute this-machine")
