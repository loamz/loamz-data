#!/usr/bin/env python3
"""Prove Superset cache isolation through the real Data door and gVisor runner.

Requires the dev dependencies (Keycloak, RustFS and OpenBao), the Superset venv,
a built server/runner and worker, and LOAMZ_DEV_ACCOUNTS if outside the main checkout.
"""
import base64
import json
import os
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

root = Path(__file__).resolve().parents[1]
os.chdir(root)
cache = Path(os.environ.get("LOAMZ_CACHE", Path.home() / ".cache/loamz"))
bin_dir = Path(os.environ.get("LOAMZ_BIN_DIR", "target/debug"))
work = Path(tempfile.mkdtemp(prefix="loamz-superset-smoke-"))
work.chmod(0o700)
print(f"Smoke logs: {work}", flush=True)
procs = []
def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]
api_port, bi_port, flight_port = port(), port(), port()
api = f"http://127.0.0.1:{api_port}"
bi = f"http://127.0.0.1:{bi_port}"
bao = "http://127.0.0.1:8200"
ref = f"loamz-data/{work.name}"
common = Path(subprocess.check_output(["git", "rev-parse", "--path-format=absolute", "--git-common-dir"], text=True).strip()).parent
os.environ.setdefault("LOAMZ_DEV_ACCOUNTS", str(common / ".dev/accounts.json"))

def request(method, url, body=None, headers=None, expected=(200, 201, 202, 204), response_headers=False):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(url, data=data, headers={"Content-Type": "application/json", **(headers or {})}, method=method)
    try:
        with urllib.request.urlopen(req, timeout=110) as r:
            if response_headers:
                return r.headers
            status, raw = r.status, r.read()
    except urllib.error.HTTPError as e:
        status, raw = e.code, e.read()
    if status not in expected:
        raise RuntimeError(f"{method} {urllib.parse.urlsplit(url).path}: {status} {raw[:500]!r}")
    return json.loads(raw) if raw.startswith((b"{", b"[")) else raw

def vault(method, path, body=None):
    return request(method, f"{bao}/v1/secret/{path}/{ref}", body, {"X-Vault-Token": "loamz-dev-only"})

def spawn(name, args, env):
    with (work / f"{name}.log").open("w") as log:
        proc = subprocess.Popen(args, env={**os.environ, **env}, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
    procs.append(proc.pid)
    return proc

def ready(url, seconds, process=None):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if process is not None and process.poll() is not None:
            raise RuntimeError(f"Process exited {process.returncode} waiting for {url}")
        try:
            with urllib.request.urlopen(url, timeout=1):
                return
        except OSError:
            time.sleep(0.2)
    raise RuntimeError(f"Timed out waiting for {url}")

try:
    subprocess.run(["bash", "-ec", 'source scripts/lib-superset.sh; superset_start "$1" "$2"', "superset", str(work / "superset"), str(bi_port)], check=True, timeout=120)
    procs.append(int((work / "superset/pid").read_text()))
    vault("POST", "data", {"data": {"key": (work / "superset/key").read_text()}})
    tokenfile = work / "bao.token"
    tokenfile.write_text("loamz-dev-only")
    tokenfile.chmod(0o600)
    srv = spawn("server", [bin_dir / "loamz-data", "serve"], {
        "LOAMZ_DATA_LISTEN": f"127.0.0.1:{api_port}", "LOAMZ_DATA_FLIGHT_LISTEN": f"127.0.0.1:{flight_port}",
        "LOAMZ_DATA_DATABASE_URL": f"sqlite:{work}/data.db?mode=rwc",
        "LOAMZ_DATA_BUCKET": "loamz-data", "LOAMZ_DATA_BUCKET_ENDPOINT": "http://127.0.0.1:9000", "LOAMZ_DATA_BUCKET_STS_ENDPOINT": "http://127.0.0.1:9000",
        "LOAMZ_DATA_BUCKET_KEY_ID_REF": "loamz-data/bucket#key_id", "LOAMZ_DATA_BUCKET_SECRET_REF": "loamz-data/bucket#secret",
        "LOAMZ_DATA_RATE_LIMIT_PER_MINUTE": "100000", "LOAMZ_DATA_RATE_LIMIT_BURST": "5000",
        "LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV": "true", "LOAMZ_DATA_STORAGE_ALLOW_PRIVATE": "true",
        "LOAMZ_DATA_OPENBAO_ADDR": bao, "LOAMZ_DATA_OPENBAO_TOKEN_FILE": str(tokenfile),
        "LOAMZ_DATA_OIDC_ISSUER": "http://127.0.0.1:8082/realms/loamz",
        "LOAMZ_DATA_SUPERSET_URL": bi, "LOAMZ_DATA_SUPERSET_DATA_URL": api, "LOAMZ_DATA_SUPERSET_KEY_REF": f"{ref}#key",
    })
    ready(api + "/readyz", 30, srv)
    ready(bi + "/superset-ui/health", 20)
    def token(name):
        return subprocess.check_output([sys.executable, "deploy/dev/token.py", name], text=True).strip()
    ana, bob = token("ana"), token("bob")
    claims = json.loads(base64.urlsafe_b64decode(bob.split(".")[1] + "==="))
    bob_principal = "user:" + claims["sub"]
    def call(method, path, body=None, who=ana, **kwargs):
        return request(method, api + "/api/v1" + path, body, {"Authorization": f"Bearer {who}"}, **kwargs)
    me = call("GET", "/me")
    org = next(v["id"] for v in me["orgs"] if v["alias"] == "acme")
    call("POST", f"/orgs/{org}/account", {}, expected=(201, 409))
    call("POST", f"/orgs/{org}/workspaces", {"name": "Superset cache smoke"})
    ws = next(v["id"] for v in call("GET", f"/orgs/{org}/workspaces")["items"] if v["name"] == "Superset cache smoke")
    w = f"/workspaces/{ws}"
    call("PUT", w + "/members", {"principal": bob_principal, "role": "user"})
    call("PUT", w + "/entitlements", {"principal": bob_principal, "entitlement": "sql-access"})
    def make(kind, parent, name):
        return call("POST", w + "/securables", {"kind": kind, "parent_id": parent, "name": name})["id"]
    catalog = make("catalog", "", "cacheproof")
    schema = make("schema", catalog, "main")
    seed = ["uv", "run", "--quiet", "--script", "scripts/iceberg_seed.py", api + "/api/v1" + w + "/iceberg",
            "cacheproof", "main.rows", "label VARCHAR"]
    subprocess.run(seed, input=json.dumps([["ana-only"], ["shared"]]), text=True, check=True,
                   env={**os.environ, "LZ_TOKEN": ana}, timeout=120)
    table = next(item["id"] for item in call("GET", w + f"/securables?parent_id={schema}")["items"] if item["name"] == "rows")
    call("PUT", w + f"/securables/{table}/grants", {"principal": bob_principal, "role": "reader"})
    policy = w + f"/securables/{table}/policy"
    call("PUT", policy, {"row_filter": "label = 'shared'", "masks": {}})
    target = call("POST", w + "/compute/targets", {"name": "superset-smoke", "max_memory_mb": 2048, "max_cpu_millis": 1000})
    secret = work / "agent.secret"
    secret.write_text(target["secret"])
    secret.chmod(0o600)
    agent = spawn("agent", [bin_dir / "loamz-runner", "agent"], {
        "LOAMZ_DATA_URL": api, "LOAMZ_AGENT_SECRET_FILE": str(secret), "LOAMZ_RUNSC": str(cache / "runsc"),
        "LOAMZ_ROOTFS": str(cache / "rootfs"), "LOAMZ_WORK": str(work / "agent"), "LOAMZ_PLATFORM": "ptrace",
        "LOAMZ_WORKER_BIN": os.environ.get("LOAMZ_WORKER_BIN", str(common / "target/debug/loamz-worker")),
    })
    end = time.monotonic() + 30
    while not call("GET", w + "/compute/targets")["items"][0]["online"]:
        if time.monotonic() > end or agent.poll() is not None:
            raise RuntimeError("Agent did not become online")
        time.sleep(0.25)
    def cookie(who):
        ticket = call("POST", w + "/superset-ui/session", {}, who=who)["ticket"]
        exchange = api + "/superset-ui/exchange?" + urllib.parse.urlencode({"quiet": 1, "ticket": ticket})
        headers = request("GET", exchange, headers={"Host": f"s-{ws}.localhost:{api_port}"}, response_headers=True)
        return headers["Set-Cookie"].split(";", 1)[0]

    ana_cookie, bob_cookie = cookie(ana), cookie(bob)

    def su(method, path, body=None, session=ana_cookie, **kwargs):
        return request(method, api + "/superset-ui/api/v1/" + path, body,
                       {"Host": f"s-{ws}.localhost:{api_port}", "Cookie": session}, **kwargs)

    db = next(row["id"] for row in su("GET", "database/")["result"] if row["database_name"] == f"loamz-{ws}")
    dataset = su("POST", "dataset/", {"database": db, "catalog": "cacheproof", "schema": "main", "table_name": "rows"})["id"]
    if isinstance(dataset, dict):
        dataset = dataset["id"]
    dash = su("POST", "dashboard/", {"dashboard_title": "Cache proof", "published": True})["id"]
    chart = su("POST", "chart/", {"slice_name": "Cache proof chart", "datasource_id": dataset,
                                 "datasource_type": "table", "viz_type": "table", "dashboards": [dash], "params": "{}"})["id"]
    layout = {
        "DASHBOARD_VERSION_KEY": "v2",
        "ROOT_ID": {"id": "ROOT_ID", "type": "ROOT", "children": ["GRID_ID"]},
        "GRID_ID": {"id": "GRID_ID", "type": "GRID", "children": ["ROW-proof"]},
        "ROW-proof": {"id": "ROW-proof", "type": "ROW", "parents": ["ROOT_ID", "GRID_ID"], "children": ["CHART-proof"]},
        "CHART-proof": {"id": "CHART-proof", "type": "CHART", "parents": ["ROOT_ID", "GRID_ID", "ROW-proof"],
                        "children": [], "meta": {"chartId": chart, "width": 12, "height": 36}},
    }
    su("PUT", f"dashboard/{dash}", {"position_json": json.dumps(layout)})
    payload = {
        "datasource": {"id": dataset, "type": "table"},
        "queries": [{"columns": ["label"], "metrics": [], "row_limit": 10}],
        "form_data": {"dashboardId": dash, "slice_id": chart},
        "result_format": "json", "result_type": "full",
    }

    def chart_rows(session):
        answer = su("POST", "chart/data", payload, session=session)["result"][0]
        assert answer["status"] == "success", answer.get("error")
        assert not answer["is_cached"], "a governed row result came from cache"
        return sorted(row["label"] for row in answer["data"])

    state = f"dashboard/{dash}/filter_state"
    key = su("POST", state, {"value": json.dumps({"label": "ana-only"})})["key"]
    assert "ana-only" in json.dumps(su("GET", f"{state}/{key}"))
    su("GET", f"{state}/{key}", session=bob_cookie, expected=(404,))
    print("Redis filter state: Ana reads her key; Bob gets 404 for the same key", flush=True)
    assert chart_rows(ana_cookie) == ["ana-only", "shared"]
    assert chart_rows(ana_cookie) == ["ana-only", "shared"]
    assert chart_rows(bob_cookie) == ["shared"]
    print("Same chart and workspace: Ana sees 2 rows twice; Bob sees only his 1 governed row", flush=True)
    call("PUT", policy, {"row_filter": "label = 'none'", "masks": {}})
    assert chart_rows(bob_cookie) == []
    print("Changed the Loamz row policy: Bob's next identical query returns 0 rows", flush=True)

    venv = cache / "superset-venv-7/bin/python"
    redis_dir = work / "superset"
    container = (redis_dir / "redis.id").read_text().strip()
    redis_port = subprocess.check_output(["docker", "port", container, "6379/tcp"], text=True).strip().rsplit(":", 1)[1]
    subprocess.run([venv, "-c", """
from pathlib import Path
import redis
import sys

password = Path(sys.argv[1]).read_text().strip()
options = {"host": "127.0.0.1", "port": int(sys.argv[2]), "password": password, "socket_timeout": 2}
ui = redis.Redis(db=0, **options)
rates = redis.Redis(db=1, **options)
keys = list(ui.scan_iter())
assert keys and all(key.startswith(b"loamz:ui:v1:") for key in keys)
assert all(0 < ui.ttl(key) <= 3600 for key in keys)
assert next(rates.scan_iter(match="*loamz:superset*"), None), "no Redis rate counters"
print("Redis contains expiring UI state and shared rate counters")
""", redis_dir / "redis.password", redis_port], check=True, timeout=10)
    dashboard_script = [venv, "scripts/superset-dashboards.py", "--url", bi + "/superset-ui",
                        "--workspace", ws, "--door-key-file", work / "superset/key"]
    env = {**os.environ, "PYTHONPATH": str(root / "deploy/superset")}
    bundle = work / "dashboards.zip"
    subprocess.run(dashboard_script + ["export", bundle, str(dash)], env=env, check=True, timeout=20)
    su("PUT", f"dashboard/{dash}", {"dashboard_title": "Changed after export"})
    for _ in range(2):
        subprocess.run(dashboard_script + ["import", bundle], env=env, check=True, timeout=20)
        dashboards = su("GET", "dashboard/")["result"]
        assert [(row["id"], row["dashboard_title"]) for row in dashboards] == [(dash, "Cache proof")]
    assert [row["id"] for row in su("GET", "chart/")["result"]] == [chart]
    assert [row["id"] for row in su("GET", "dataset/")["result"]] == [dataset]
    print("Native export and two imports restored the title and kept the original dashboard, chart and dataset IDs", flush=True)
finally:
    for pid in reversed(procs):
        try:
            os.killpg(pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
    try:
        vault("DELETE", "metadata")
    except (OSError, RuntimeError):
        pass
    subprocess.run(["bash", "-ec", 'source scripts/lib-superset.sh; superset_redis_stop "$1"', "cleanup",
                    str(work / "superset")], check=True, timeout=15)
    for name in ("agent.secret", "bao.token", "superset/key", "superset/secret.key"):
        (work / name).unlink(missing_ok=True)
