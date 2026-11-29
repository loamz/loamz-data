#!/usr/bin/env python3
"""Pipelines v2 against the running dev stack (scripts/dev.sh with Airflow and a started compute): a new pipeline is `starting`, then active
(never paused); a run is given typed parameters; a backfill makes the runs of its periods; a stranger gets 404.

  python3 scripts/pipelines-v2-smoke.py            # as ana, in her workspace "Main"
"""

import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BASE = os.environ.get("LOAMZ_DATA_URL", "http://127.0.0.1:8020")
ENV = {**os.environ, "LOAMZ_DEV_ACCOUNTS": f"{ROOT}/.dev/accounts.json"}


def token(who: str) -> str:
    return subprocess.run(["python3", f"{ROOT}/deploy/dev/token.py", who], env=ENV, capture_output=True, text=True, check=True).stdout.strip()


def call(who: str, method: str, path: str, body: dict | None = None) -> tuple[int, dict]:
    request = urllib.request.Request(
        BASE + path,
        method=method,
        data=json.dumps(body).encode() if body is not None else None,
        headers={"Authorization": f"Bearer {token(who)}", "Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as reply:
            raw = reply.read()
            return reply.status, json.loads(raw) if raw else {}
    except urllib.error.HTTPError as error:
        raw = error.read()
        return error.code, json.loads(raw) if raw else {}


def check(ok: bool, what: str) -> None:
    print(("PASS  " if ok else "FAIL  ") + what)
    if not ok:
        sys.exit(1)


def until(what: str, probe, seconds: int = 120):
    end = time.time() + seconds
    while time.time() < end:
        value = probe()
        if value:
            return value
        time.sleep(2)
    check(False, what)


_, workspaces = call("ana", "GET", "/api/v1/orgs/acme/workspaces")
ws = next(w["id"] for w in workspaces.get("items", workspaces) if w["name"] == "Main")
W = f"/api/v1/workspaces/{ws}"
suffix = uuid.uuid4().hex[:6]

catalog = call("ana", "POST", f"{W}/securables", {"kind": "catalog", "name": f"smoke_{suffix}"})[1]["id"]
schema = call("ana", "POST", f"{W}/securables", {"kind": "schema", "parent_id": catalog, "name": "etl"})[1]["id"]
definition = {
    "description": "smoke",
    "schedule": "0 6 * * *",
    "max_active_runs": 2,
    "params": [{"name": "day", "type": "date", "default": "2026-11-01"}, {"name": "who", "type": "string", "default": "ana"}],
    "steps": [{"id": "show", "kind": "sql", "sql": "SELECT ${day} AS day, ${who} AS who"}],
}
status, made = call("ana", "POST", f"{W}/securables", {"kind": "pipeline", "parent_id": schema, "name": "daily", "definition": definition})
check(status == 201, f"the pipeline is made ({status})")
pid = made["id"]

# 1. starting, then active; Run before Airflow has read it is a 409 that says so, never a 500.
state = next(p for p in call("ana", "GET", f"{W}/pipelines")[1]["items"] if p["id"] == pid)["state"]
check(state in ("starting", "active"), f"a new pipeline is {state}, never paused")
early = call("ana", "POST", f"{W}/pipelines/{pid}/runs", {})[0]
check(early in (202, 409), f"Run right after making it answers {early} (202 or 409 'starting'), not 500")
until("the pipeline becomes active", lambda: next(p for p in call("ana", "GET", f"{W}/pipelines")[1]["items"] if p["id"] == pid)["state"] == "active")
check(True, "the pipeline is active once Airflow has read it")

# 2. typed parameters
check(call("ana", "POST", f"{W}/pipelines/{pid}/runs", {"params": {"day": "2026-02-30"}})[0] == 400, "a day that does not exist is refused")
check(call("ana", "POST", f"{W}/pipelines/{pid}/runs", {"params": {"nope": 1}})[0] == 400, "a parameter the pipeline does not have is refused")
check(call("ana", "POST", f"{W}/pipelines/{pid}/runs", {"params": {"day": "2026-11-20", "who": "o'brien"}})[0] == 202, "a run with parameters starts")


def runs():
    return call("ana", "GET", f"{W}/pipelines/{pid}/runs")[1]["items"]


done = until("the run finishes", lambda: next((r for r in runs() if (r.get("params") or {}).get("day") == "2026-11-20" and r["state"] in ("success", "failed")), None))
check(done["state"] == "success" and done["params"]["day"] == "2026-11-20", f"the run succeeded with its parameters {done['params']}")
step_run = done["steps"][0]["loamz_run_id"]
spec = call("ana", "GET", f"{W}/runs/{step_run}")[1]["spec"]["sql"]
check(spec == "SELECT DATE '2026-11-20' AS day, 'o''brien' AS who", f"the statement the compute got: {spec}")

# 3. backfill: three days, three runs, trigger `backfill`
status, answer = call("ana", "POST", f"{W}/pipelines/{pid}/backfills", {"from": "2026-11-25T00:00:00Z", "to": "2026-11-28T00:00:00Z"})
check(status == 202, f"the backfill starts ({status} {answer})")
until("three backfill runs finish", lambda: len([r for r in runs() if r["trigger"] == "backfill" and r["state"] == "success"]) >= 3, 240)
check(call("ana", "POST", f"{W}/pipelines/{pid}/backfills", {"from": "2020-01-01T00:00:00Z", "to": "2026-11-28T00:00:00Z"})[0] == 400, "a range of more than 100 runs is refused")

# 3b. the list has its summary and the dots
listing = call("ana", "GET", f"{W}/pipelines")[1]
summary = listing["summary"]
check(summary["total"] >= 1 and {"paused", "starting", "running", "failed_pipelines_24h", "failed_runs_24h"} <= set(summary), f"the list has its summary {summary}")
mine = next(p for p in listing["items"] if p["id"] == pid)
check(mine["recent_runs"] and mine["recent_runs"][0] == "success", f"the dots of the newest runs {mine['recent_runs']}")

# 4. a stranger sees nothing of it
check(call("bob", "GET", f"{W}/pipelines/{pid}")[0] == 404, "bob gets 404 for the pipeline")
check(call("bob", "POST", f"{W}/pipelines/{pid}/backfills", {"from": "2026-11-25T00:00:00Z", "to": "2026-11-28T00:00:00Z"})[0] == 404, "bob gets 404 for a backfill")

call("ana", "DELETE", f"{W}/securables/{catalog}")
print("done")
