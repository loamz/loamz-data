#!/usr/bin/env python3
"""Fills the development workspace Main with a believable day of work, through the real API, so the console can be judged with something in it:
a second person with access to some of it, the nyc catalog with a volume of files, saved queries, SQL and job runs (one failing), a schedule, and
MLflow experiments, runs, a trace, a model and a prompt. Development only; run it after scripts/dev.sh is up and scripts/e2e-seed.py has run.
  scripts/dev-sample.py [http://127.0.0.1:8020]"""
import json, os, subprocess, sys, time, urllib.error, urllib.request

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
api = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:8020"


def tok(who):
    return subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), who], text=True).strip()


def call(method, path, token, body=None, raw=None, ok=(200, 201, 202, 204, 409)):
    data = raw if raw is not None else (json.dumps(body).encode() if body is not None else None)
    headers = {"Authorization": "Bearer " + token}
    if body is not None:
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(api + path, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=180) as r:
            b = r.read()
            return r.status, (json.loads(b) if b[:1] in (b"{", b"[") else b)
    except urllib.error.HTTPError as e:
        if e.code in ok:
            return e.code, None
        sys.exit(f"{method} {path} -> {e.code}: {e.read()[:300]!r}")


ana, bob = tok("ana"), tok("bob")
_, me = call("GET", "/api/v1/me", ana)
org = next(o["id"] for o in me["orgs"] if o["alias"] == "acme")
ws = next(w["id"] for w in call("GET", f"/api/v1/orgs/{org}/workspaces", ana)[1]["items"] if w["name"] == "Main")
S = f"/api/v1/workspaces/{ws}"
_, bob_me = call("GET", "/api/v1/me", bob)
bob_id = bob_me["subject"]
call("PUT", f"{S}/members", ana, {"principal": f"user:{bob_id}" if not bob_id.startswith("user:") else bob_id, "role": "user"})

items = lambda parent: call("GET", f"{S}/securables" + (f"?parent_id={parent}" if parent else ""), ana)[1]["items"]
find = lambda parent, name: next((i["id"] for i in items(parent) if i["name"] == name), None)
mk = lambda kind, parent, name: find(parent, name) or call("POST", f"{S}/securables", ana, {"kind": kind, "parent_id": parent, "name": name})[1]["id"]

nyc = find("", "nyc")
nyc_main = find(nyc, "main")
uploads = mk("volume", nyc_main, "uploads")
results = mk("volume", nyc_main, "results")
call("PUT", f"{S}/securables/{nyc}/grants", ana, {"principal": f"user:{bob_id}", "role": "reader"})
call("PUT", f"{S}/securables/{nyc_main}/grants", ana, {"principal": f"user:{bob_id}", "role": "contributor"})

# One more day of trips, as a file someone dropped into a volume (the columns of nyc.main.trips).
rows = "\n".join(f"{1000 + i},2025-03-10 {i % 24:02d}:{(i * 7) % 60:02d}:00,{round(1.0 + (i % 17) * 0.7, 1)},{round(5.0 + (i % 23) * 1.3, 1)}" for i in range(200))
call("PUT", f"{S}/volumes/{uploads}/files/trips_2025-03-10.csv", ana, raw=("trip_id,pickup_ts,distance,fare\n" + rows + "\n").encode())
call("PUT", f"{S}/volumes/{uploads}/files/summary.py", ana, raw=b"import duckdb\nprint(duckdb.sql(\"select 42 as answer\").fetchall())\n")
call("PUT", f"{S}/volumes/{uploads}/files/busiest_hours.sql", ana, raw=b"SELECT hour(CAST(pickup_ts AS TIMESTAMP)) AS hour, count(*) AS trips FROM nyc.main.trips GROUP BY 1 ORDER BY trips DESC LIMIT 5;\n")
call("PUT", f"{S}/volumes/{uploads}/files/broken.py", ana, raw=b"import duckdb\nprint(duckdb.sql('select * from missing_table'))\n")

have = {q["name"] for q in call("GET", f"{S}/queries", ana)[1]["items"]}
for name, sql in [
    ("Trips per hour", "SELECT date_trunc('hour', CAST(pickup_ts AS TIMESTAMP)) AS hour, count(*) AS trips FROM nyc.main.trips GROUP BY 1 ORDER BY 1"),
    ("Fare by distance", "SELECT round(distance) AS miles, avg(fare) AS avg_fare FROM nyc.main.trips GROUP BY 1 ORDER BY 1"),
    ("Longest trips", "SELECT * FROM nyc.main.trips ORDER BY distance DESC LIMIT 20"),
]:
    if name not in have:
        call("POST", f"{S}/queries", ana, {"name": name, "sql": sql})

call("POST", f"{S}/imports", ana, {"target": "nyc.main.trips_mar10", "volume": uploads, "path": "trips_2025-03-10.csv"})
time.sleep(8)
for sql in ["SELECT count(*) FROM nyc.main.trips", "SELECT avg(fare) FROM nyc.main.trips WHERE distance > 5", "SELECT nope FROM nyc.main.trips"]:
    call("POST", f"{S}/sql/statements", ana, {"sql": sql, "wait_s": 30})
call("POST", f"{S}/sql/statements", bob, {"sql": "SELECT count(*) FROM nyc.main.trips", "wait_s": 30}, ok=(200, 201, 202, 204, 403, 409))
for f in ("summary.py", "broken.py"):
    call("POST", f"{S}/runs", ana, {"file": {"volume": uploads, "path": f}, "output": results, "timeout_s": 60})
if not any(x["name"] == "Nightly trips summary" for x in call("GET", f"{S}/schedules", ana)[1]["items"]):
    call("POST", f"{S}/schedules", ana, {"name": "Nightly trips summary", "cron": "0 2 * * *", "sql": "SELECT count(*) AS trips FROM nyc.main.trips"})

# MLflow, through the gateway, as the standard client would.
M = f"{S}/mlflow/api/2.0/mlflow"
mlf = lambda path, body: (call("POST", f"{M}/{path}", ana, body)[1] or {})
exp = mlf("experiments/create", {"name": "nyc.main.fare_model"}).get("experiment_id") or call("GET", f"{M}/experiments/get-by-name?experiment_name=nyc.main.fare_model", ana)[1]["experiment"]["experiment_id"]
for n, (depth, lr) in enumerate([(3, 0.1), (5, 0.1), (5, 0.05), (8, 0.05)]):
    run = mlf("runs/create", {"experiment_id": exp, "run_name": f"gbm-depth{depth}-lr{lr}", "start_time": int(time.time() * 1000) - 600000 + n * 60000})["run"]["info"]["run_id"]
    mlf("runs/log-batch", {"run_id": run, "params": [{"key": "max_depth", "value": str(depth)}, {"key": "learning_rate", "value": str(lr)}],
                           "metrics": [{"key": "rmse", "value": round(4.1 - n * 0.35 - step * 0.05, 3), "step": step, "timestamp": int(time.time() * 1000)} for step in range(5)],
                           "tags": [{"key": "mlflow.source.name", "value": "train.py"}]})
    mlf("runs/update", {"run_id": run, "status": "FINISHED", "end_time": int(time.time() * 1000)})
print(f"sample data in workspace Main ({ws}): second person, nyc.main.uploads with files, queries, runs, a schedule, an experiment with 4 runs")
