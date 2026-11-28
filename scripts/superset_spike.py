"""The spike of proposal 0019: The installed Apache Superset behind our security manager (deploy/superset), two people of two workspaces. Run it through
scripts/superset-spike.sh."""
import json, os, sys, time, urllib.error, urllib.request

port, folder = sys.argv[1], sys.argv[2]
os.environ["LOAMZ_DOOR_KEY_FILE"] = os.path.join(folder, "door.key")
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "deploy", "superset"))
from loamz_superset.security import sign  # noqa: E402

made = json.load(open(os.path.join(folder, "made.json")))
BASE = f"http://127.0.0.1:{port}/superset"
failed = []


def call(method, path, who=None, body=None, header=None, token=None):
    headers = {"Content-Type": "application/json", "Accept": "application/json"}
    if header is not None:
        headers["X-Loamz-Identity"] = header
    elif who:
        headers["X-Loamz-Identity"] = sign(*who)
    if token:
        headers["X-Loamz-Token"] = token
    req = urllib.request.Request(BASE + path, method=method, headers=headers, data=json.dumps(body).encode() if body is not None else None)

    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **k):
            return None

    opener = urllib.request.build_opener(NoRedirect)
    try:
        with opener.open(req, timeout=60) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw[:1] in (b"{", b"[") else raw.decode()[:200]), r.headers
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, json.loads(raw), e.headers
        except ValueError:
            return e.code, raw.decode()[:200], e.headers


def check(name, ok, detail=""):
    print(("ok   " if ok else "FAIL ") + name + (f": {detail}" if detail and not ok else ""))
    if not ok:
        failed.append(name)


ana, bob = ("ana", "wsa"), ("bob", "wsb")
ids = lambda body, key="id": sorted(r[key] for r in body.get("result", []))

s, _, h = call("GET", "/health")
check("Superset answers under its prefix /superset", s == 200, str(s))
check("it sets no frame-blocking header (the door's frame-ancestors is the rule)", "x-frame-options" not in {k.lower() for k in h.keys()}, str(dict(h)))
for name, header in (("no header", None), ("a forged header", "ana|wsa|editor|1|||" + "0" * 64), ("an old header", sign("ana", "wsa", now=int(time.time()) - 3600))):
    s, body, _ = call("GET", "/api/v1/dashboard/", header=header)
    check(f"{name} is no way in", s in (401, 403, 302), f"{s} {str(body)[:100]}")
s, body, _ = call("GET", "/api/v1/dashboard/", ana)
check("a person is made on first sight and sees the dashboards", s == 200, f"{s} {body}")
check("ana sees her workspace's dashboard and nothing of the other", ids(body) == [made["wsa"]["dashboard"]], str(ids(body)))
s, body, _ = call("GET", "/api/v1/dashboard/", bob)
check("bob sees his workspace's dashboard only", s == 200 and ids(body) == [made["wsb"]["dashboard"]], f"{s} {ids(body) if isinstance(body, dict) else body}")
for kind, key in (("dataset", "dataset"), ("chart", "chart"), ("database", "database")):
    s, body, _ = call("GET", f"/api/v1/{kind}/", ana)
    check(f"ana lists only her workspace's {kind}s", s == 200 and ids(body) == [made["wsa"][key]], f"{s} {ids(body) if isinstance(body, dict) else body}")
    s, _, _ = call("GET", f"/api/v1/{kind}/{made['wsb'][key]}", ana)
    check(f"ana cannot open the other workspace's {kind} by id", s in (403, 404), str(s))
s, body, _ = call("GET", f"/api/v1/dashboard/{made['wsb']['dashboard']}", ana)
check("nor the other workspace's dashboard by id", s in (403, 404), str(s))

sql = {"database_id": made["wsa"]["database"], "sql": "select region, amount from sales_wsa order by amount", "runAsync": False, "schema": None, "client_id": "spike1"}
s, body, _ = call("POST", "/api/v1/sqllab/execute/", ana, sql, token="tok-for-ana")
check("SQL Lab runs on the workspace's own database", s == 200 and len(body.get("data", [])) == 2, f"{s} {str(body)[:200]}")
s, body, _ = call("POST", "/api/v1/sqllab/execute/", ana, {**sql, "database_id": made["wsb"]["database"], "client_id": "spike2"})
check("SQL Lab refuses the other workspace's database (as if it did not exist)", s != 200 and "not found" in json.dumps(body).lower() and not body.get("data"), f"{s} {str(body)[:200]}")
s, body, _ = call("POST", "/api/v1/sqllab/execute/", ana, {**sql, "sql": "drop table sales_wsa", "client_id": "spike3"})
check("and a write (the connection allows no DML)", s != 200 or bool(body.get("errors")), f"{s} {str(body)[:200]}")
s, body, _ = call("POST", "/api/v1/sqllab/execute/", ana, {**sql, "client_id": "after-refused-write"})
check("both rows are still there after the refused write", s == 200 and len(body.get("data", [])) == 2)
log = open(os.path.join(folder, "tokens.log")).read()
check("the connection is made with the person's own token, from the request", "ana@wsa|tok-for-ana" in log, log.replace("\n", " ; ")[-300:])
s, _, _ = call("POST", "/api/v1/database/", ana, {"database_name": "mine", "sqlalchemy_uri": "sqlite:////etc/passwd"})
check("a person cannot add a database (the Data server does)", s in (401, 403), str(s))
s, _, _ = call("POST", "/api/v1/dataset/", ana, {"database": made["wsb"]["database"], "table_name": "sales_wsb"})
check("nor make a dataset on another workspace's database", s in (401, 403, 404, 422), str(s))
s, body, _ = call("POST", "/api/v1/dataset/", ana, {"database": made["wsa"]["database"], "table_name": "extra_wsa"})
check("a person can make a dataset on their own workspace's database", s == 201, f"{s} {str(body)[:200]}")
s, body, _ = call("GET", "/api/v1/database/", ("loamz-data", "_service"))
check("the Data server (and only it) is Superset's administrator for databases", s == 200 and len(body.get("result", [])) == 2, f"{s} {str(body)[:200]}")
s, _, _ = call("GET", "/api/v1/database/", ("someone", "_service"))
check("nobody else gets the service workspace", s in (401, 403), str(s))
s, body, _ = call("POST", "/api/v1/chart/", ana, {"slice_name": "mine", "datasource_id": made["wsa"]["dataset"], "datasource_type": "table", "viz_type": "table", "params": "{}"})
check("a person can make a chart on their own dataset", s == 201, f"{s} {str(body)[:200]}")
chart = body.get("id") if isinstance(body, dict) else None
s, body, _ = call("GET", "/api/v1/chart/", bob)
check("and bob does not see it", s == 200 and chart not in ids(body), f"{s} {ids(body) if isinstance(body, dict) else body}")
s, _, _ = call("GET", "/api/v1/security/users/", ana)
check("the user and role admin API is not for people", s in (401, 403, 404), str(s))
s, body, _ = call("GET", "/api/v1/me/", ana)
check("Superset identifies Ana as the editor from her workspace", s == 200 and body["result"]["username"] == "ana@wsa", f"{s} {body}")
vic = ("vic", "wsa", "viewer", "Vic Viewer", "vic@acme.example")
val = ("val", "wsa", "viewer", "Val Viewer", "val@acme.example")
dash = made["wsa"]["dashboard"]
for person in (vic, val):
    s, body, _ = call("GET", "/api/v1/dashboard/", person)
    check(f"{person[0]}, a viewer, sees no dashboard before one is shared", s == 200 and ids(body) == [], f"{s} {str(body)[:200]}")
s, _, _ = call("GET", f"/api/v1/dashboard/{dash}", vic)
check("nor can open one by id", s in (403, 404), str(s))
s, body, _ = call("GET", "/api/v1/dashboard/related/viewers", ana)
picks = {r["text"]: r["value"] for r in body.get("result", [])} if isinstance(body, dict) else {}
check("the picker offers the workspace's people by name", "Vic Viewer" in picks and "Val Viewer" in picks, str(picks)[:300])
s, body, _ = call("GET", "/api/v1/dashboard/related/viewers", bob)
others = [r["text"] for r in body.get("result", [])] if isinstance(body, dict) else []
check("and never another workspace's", "Vic Viewer" not in others and "Val Viewer" not in others, str(others)[:300])
s, body, _ = call("PUT", f"/api/v1/dashboard/{dash}", ("loamz-data", "_service"), {"viewers": [picks.get("Vic Viewer", 0)], "published": True})
check("a dashboard is shared by naming its viewers", s == 200, f"{s} {str(body)[:300]}")
s, body, _ = call("GET", "/api/v1/dashboard/", vic)
check("the one named sees it", s == 200 and ids(body) == [dash], f"{s} {str(body)[:200]}")
s, _, _ = call("GET", f"/api/v1/dashboard/{dash}", vic)
check("and opens it", s == 200, str(s))
query = {"datasource": {"id": made["wsa"]["dataset"], "type": "table"}, "queries": [{"columns": ["region"], "metrics": [], "row_limit": 10}], "form_data": {"dashboardId": dash, "slice_id": made["wsa"]["chart"]}, "result_format": "json", "result_type": "full"}
s, body, _ = call("POST", "/api/v1/chart/data", vic, query, token="tok-for-vic")
check("its chart loads for them, queried as them", s == 200, f"{s} {str(body)[:300]}")
s, body, _ = call("GET", "/api/v1/dashboard/", val)
check("another viewer does not see it", s == 200 and ids(body) == [], f"{s} {str(body)[:200]}")
for what, path, payload in (
    ("a chart", "/api/v1/chart/", {"slice_name": "v", "datasource_id": made["wsa"]["dataset"], "datasource_type": "table", "viz_type": "table", "params": "{}"}),
    ("a dataset", "/api/v1/dataset/", {"database": made["wsa"]["database"], "table_name": "extra_wsa"}),
    ("a dashboard", "/api/v1/dashboard/", {"dashboard_title": "v"}),
    ("SQL", "/api/v1/sqllab/execute/", {**sql, "client_id": "spikev"}),
):
    s, _, _ = call("POST", path, vic, payload)
    check(f"a viewer cannot make {what}", s in (401, 403), str(s))
s, _, _ = call("PUT", f"/api/v1/dashboard/{dash}", vic, {"dashboard_title": "hijacked"})
check("nor change a dashboard", s in (401, 403), str(s))
s, body, _ = call("POST", "/api/v1/chart/", ("vic", "wsa", "editor"), {"slice_name": "now an analyst", "datasource_id": made["wsa"]["dataset"], "datasource_type": "table", "viz_type": "table", "params": "{}"})
check("made an analyst, the same person can (the change holds on the next request)", s == 201, f"{s} {str(body)[:200]}")
rss = 0
try:
    pid = int(open(os.path.join(folder, "superset.pid")).read())
    rss = int([l for l in open(f"/proc/{pid}/status") if l.startswith("VmRSS")][0].split()[1]) // 1024
except Exception as e:  # noqa: BLE001
    print("rss unknown", e)
print(f"memory: Superset's process holds {rss} MiB after these calls")
print("FAILED: " + ", ".join(failed) if failed else "all checks held")
sys.exit(1 if failed else 0)
