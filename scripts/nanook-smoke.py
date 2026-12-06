#!/usr/bin/env python3
"""SQL on Polars Nanook, end to end: real sign-ins, Iceberg tables made through the catalog, a compute agent whose SQL engine is Nanook on
a Ray cluster, and the statements the product and its tests send. Prints each statement and what came back; exits non-zero if one that
must work did not.

Needs the dev stack (docker compose -f deploy/dev/compose.yml up -d; deploy/dev/seed.py), `cargo build -p loamz-data-server -p
loamz-runner`, ~/.cache/loamz/{runsc,rootfs} (jobs still run in gVisor), a Ray head (`ray start --head`), and the agent's Nanook settings:
LOAMZ_NANOOK_PYTHON (a venv with polars, polars-nanook, polars-nanook-ray and pyiceberg), LOAMZ_NANOOK_WORKSPACE,
LOAMZ_NANOOK_CLIENT_ID_FILE and LOAMZ_NANOOK_CLIENT_SECRET_FILE; LOAMZ_NANOOK_RAY_ADDRESS (default auto).

  scripts/nanook-smoke.py
"""
import base64, json, os, signal, socket, subprocess, sys, tempfile, time, urllib.error, urllib.request

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
BIN_DIR = os.environ.get("LOAMZ_BIN_DIR", "target/debug")
PY = os.environ["LOAMZ_NANOOK_PYTHON"]
S3, BAO = "http://127.0.0.1:9000", "http://127.0.0.1:8200"


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


API = f"http://127.0.0.1:{free_port()}"
work = tempfile.mkdtemp(prefix="loamz-nanook-")
procs: list[subprocess.Popen] = []
failures: list[str] = []


def token(who: str) -> str:
    return subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), who], text=True).strip()


def subject(tok: str) -> str:
    payload = tok.split(".")[1]
    return json.loads(base64.urlsafe_b64decode(payload + "=" * (-len(payload) % 4)))["sub"]


def call(method, path, tok, body=None, ok=(200, 201, 202, 204)):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(API + path, data=data, method=method,
                                 headers={"Authorization": "Bearer " + tok, **({"Content-Type": "application/json"} if body is not None else {})})
    try:
        with urllib.request.urlopen(req, timeout=180) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw and r.headers.get("Content-Type", "").startswith("application/json") else raw)
    except urllib.error.HTTPError as e:
        out = e.read()
        if e.code in ok:
            return e.code, out
        sys.exit(f"{method} {path} -> {e.code}: {out[:300]!r}")


def step(msg: str) -> None:
    print(f"  {msg}", flush=True)


# Made through the workspace's Iceberg REST catalog with pyiceberg, as any client would; the catalog vends the write credentials.
SEED = r"""
import json, sys, datetime, pyarrow as pa
from pyiceberg.catalog import load_catalog
req = json.load(sys.stdin)
for t in req["tables"]:
    cat = load_catalog("lz", type="rest", uri=req["uri"], warehouse=t["warehouse"], token=req["token"])
    fields = {"long": pa.int64(), "string": pa.string(), "double": pa.float64(), "timestamp": pa.timestamp("us")}
    schema = pa.schema([(n, fields[k]) for n, k in t["columns"]])
    cols = list(zip(*t["rows"]))
    data = {}
    for (n, k), values in zip(t["columns"], cols):
        data[n] = [datetime.datetime.fromisoformat(v) for v in values] if k == "timestamp" else list(values)
    table = cat.create_table(t["name"], schema=schema)
    table.append(pa.table(data, schema=schema))
    print(t["warehouse"] + "." + t["name"], len(t["rows"]))
"""


def stop() -> None:
    for p in procs:
        p.send_signal(signal.SIGTERM)
    for p in procs:
        try:
            p.wait(20)
        except subprocess.TimeoutExpired:
            p.kill()


urllib.request.urlopen(urllib.request.Request(BAO + "/v1/secret/data/loamz-data/bucket", data=json.dumps({"data": {"key_id": "loamz-dev", "secret": "loamz-dev-only"}}).encode(),
                                              headers={"X-Vault-Token": "loamz-dev-only"}, method="POST")).read()
os.makedirs(work + "/bao")
open(work + "/bao/token", "w").write("loamz-dev-only")
try:
    env = {**os.environ, "LOAMZ_DATA_LISTEN": API.removeprefix("http://"), "LOAMZ_DATA_DATABASE_URL": f"sqlite:{work}/d.db?mode=rwc",
           "LOAMZ_DATA_BUCKET": "loamz-data", "LOAMZ_DATA_BUCKET_ENDPOINT": S3, "LOAMZ_DATA_BUCKET_KEY_ID_REF": "loamz-data/bucket#key_id",
           "LOAMZ_DATA_BUCKET_SECRET_REF": "loamz-data/bucket#secret", "LOAMZ_DATA_BUCKET_STS_ENDPOINT": S3, "LOAMZ_DATA_RATE_LIMIT_PER_MINUTE": "100000",
           "LOAMZ_DATA_RATE_LIMIT_BURST": "5000", "LOAMZ_DATA_STORAGE_ALLOW_PRIVATE": "true", "LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV": "true",
           "LOAMZ_DATA_OPENBAO_ADDR": BAO, "LOAMZ_DATA_OPENBAO_TOKEN_FILE": work + "/bao/token", "LOAMZ_DATA_OIDC_ISSUER": "http://127.0.0.1:8082/realms/loamz"}
    procs.append(subprocess.Popen([os.path.join(ROOT, BIN_DIR, "loamz-data"), "serve"], env=env, stdout=open(f"{work}/server.log", "w"), stderr=subprocess.STDOUT))
    for _ in range(100):
        try:
            urllib.request.urlopen(API + "/readyz", timeout=1)
            break
        except Exception:  # noqa: BLE001
            time.sleep(0.1)
    ana, bob = token("ana"), token("bob")
    org = next(o["id"] for o in call("GET", "/api/v1/me", ana)[1]["orgs"] if o["alias"] == "acme")
    call("POST", f"/api/v1/orgs/{org}/account", ana, {}, ok=(201, 409))
    call("POST", f"/api/v1/orgs/{org}/workspaces", ana, {"name": "Nanook"}, ok=(201, 409))
    ws = next(x["id"] for x in call("GET", f"/api/v1/orgs/{org}/workspaces", ana)[1]["items"] if x["name"] == "Nanook")
    S = f"/api/v1/workspaces/{ws}"
    mk = lambda kind, parent, name: call("POST", f"{S}/securables", ana, {"kind": kind, "parent_id": parent, "name": name})[1]["id"]
    shop = mk("catalog", "", "shop"); shop_main = mk("schema", shop, "main")
    nyc = mk("catalog", "", "nyc"); mk("schema", nyc, "main")
    seed = {"uri": API + S + "/iceberg", "token": ana, "tables": [
        {"warehouse": "shop", "name": "main.orders", "columns": [["order_id", "long"], ["region", "string"], ["amount", "long"], ["email", "string"]],
         "rows": [[1, "north", 120, "a@x.io"], [2, "south", 80, "b@x.io"], [3, "north", 200, "c@x.io"], [4, "east", 50, "d@x.io"], [5, "south", 300, "e@x.io"]]},
        {"warehouse": "nyc", "name": "main.trips", "columns": [["trip_id", "long"], ["ts", "timestamp"], ["distance", "double"], ["fare", "double"], ["zone", "string"]],
         "rows": [[1, "2025-03-03T08:10:00", 1.2, 7.5, "a"], [2, "2025-03-03T09:20:00", 3.4, 15.0, "b"], [3, "2025-03-04T18:05:00", 0.6, 5.0, "a"],
                  [4, "2025-03-05T23:59:00", 7.9, 31.25, "c"], [5, "2025-03-09T12:00:00", 2.5, 11.0, "b"], [6, "2025-03-09T13:30:00", 2.6, 12.5, None]]},
    ]}
    made = subprocess.run([PY, "-I", "-c", SEED], input=json.dumps(seed), text=True, capture_output=True)
    if made.returncode:
        sys.exit("seeding failed: " + made.stderr[-600:])
    step("Iceberg tables made through the catalog with pyiceberg: " + ", ".join(made.stdout.split("\n")[:2]))
    orders = next(i["id"] for i in call("GET", f"{S}/securables?parent_id={shop_main}", ana)[1]["items"] if i["name"] == "orders")

    _, t = call("POST", f"{S}/compute/targets", ana, {"name": "nanook", "max_memory_mb": 2048, "max_cpu_millis": 1000})
    secret = f"{work}/agent.secret"
    open(secret, "w").write(t["secret"]); os.chmod(secret, 0o600)
    cache = os.path.expanduser("~/.cache/loamz")
    aenv = {**os.environ, "LOAMZ_DATA_URL": API, "LOAMZ_AGENT_SECRET_FILE": secret, "LOAMZ_RUNSC": f"{cache}/runsc", "LOAMZ_ROOTFS": f"{cache}/rootfs",
            "LOAMZ_WORK": f"{work}/agent", "LOAMZ_PLATFORM": os.environ.get("LOAMZ_PLATFORM", "ptrace"), "LOAMZ_NANOOK_PROVIDER": "ray"}
    procs.append(subprocess.Popen([os.path.join(ROOT, BIN_DIR, "loamz-runner"), "agent"], env=aenv, stdout=open(f"{work}/agent.log", "w"), stderr=subprocess.STDOUT))
    for _ in range(150):
        time.sleep(0.2)
        if call("GET", f"{S}/compute/targets", ana)[1]["items"][0]["online"]:
            break
    step("the agent connected out with Nanook (Ray) as its SQL engine")

    def sql(who: str, statement: str, **extra: object) -> dict:
        _, r = call("POST", f"{S}/sql/statements", who, {"sql": statement, "wait_s": 120, **extra})
        return r

    t0 = time.time()
    r = sql(ana, "SELECT region, count(*) AS orders, sum(amount) AS total FROM shop.main.orders GROUP BY region ORDER BY total DESC")
    step(f"first statement (starts the Nanook cluster): {r['state']} in {time.time() - t0:.1f} s, {r.get('stdout', '')}")
    if r["state"] != "succeeded":
        print(json.dumps({k: r.get(k) for k in ("state", "error", "stderr")}))
        print(open(f"{work}/agent.log").read()[-2000:])
        sys.exit(1)
    print("    columns:", [c["name"] for c in r["result"]["columns"]], "rows:", r["result"]["rows"])
    if r["result"]["rows"] != [["south", 2, 380], ["north", 2, 320], ["east", 1, 50]]:
        failures.append("the grouped orders came back wrong")

    # What compute-smoke, ingest-smoke and the browser test send, and what Superset writes; each must run on Polars SQL.
    statements = [
        ("SELECT count(*) AS n, sum(amount) AS total FROM shop.main.orders", [[5, 750]]),
        ("SELECT count(*) FROM shop.main.orders", [[5]]),
        ("SELECT count(*), sum(amount) FROM shop.main.orders", [[5, 750]]),
        ("SELECT 42 AS answer", [[42]]),
        ("SELECT count(*) AS total FROM nyc.main.trips", [[6]]),
        ("SELECT round(distance) AS miles, count(*) AS trips, round(avg(fare), 2) AS avg_fare FROM nyc.main.trips GROUP BY 1 ORDER BY 1", None),
        ("SELECT zone AS zone, sum(fare) AS \"SUM(fare)\" FROM nyc.main.trips GROUP BY zone ORDER BY \"SUM(fare)\" DESC LIMIT 10000", None),
        ("SELECT date_trunc('day', CAST(ts AS TIMESTAMP)) AS __timestamp, count(*) AS count FROM nyc.main.trips GROUP BY date_trunc('day', CAST(ts AS TIMESTAMP)) ORDER BY 1 LIMIT 10000", None),
        ("SELECT * FROM (SELECT zone, fare FROM nyc.main.trips) AS virtual_table LIMIT 1001", None),
        ("WITH r AS (SELECT zone, fare, row_number() OVER (PARTITION BY zone ORDER BY fare DESC) AS rn FROM nyc.main.trips) SELECT zone, fare FROM r WHERE rn = 1 ORDER BY zone NULLS LAST", None),
        ("SELECT CASE WHEN fare > 10 THEN 'high' ELSE 'low' END AS band, count(DISTINCT coalesce(zone, '?')) AS zones FROM nyc.main.trips GROUP BY 1 ORDER BY 1", [["high", 3], ["low", 1]]),
        ("SELECT o.order_id, t.trip_id FROM shop.main.orders o JOIN nyc.main.trips t ON o.order_id = t.trip_id WHERE t.ts >= TIMESTAMP '2025-03-04 00:00:00' ORDER BY 1", [[3, 3], [4, 4], [5, 5]]),
        ("SELECT region, sum(amount) FROM shop.main.orders GROUP BY ALL HAVING sum(amount) > 100 ORDER BY ALL", None),
        ("SELECT * EXCLUDE (email) FROM shop.main.orders ORDER BY order_id LIMIT 2 OFFSET 1", None),
        # DuckDB's epoch() is not in Polars SQL: a known gap.
        ("SELECT strftime(ts, '%Y-%m-%d') AS day, epoch(ts) AS s FROM nyc.main.trips LIMIT 1", "gap"),
        ("SELECT o.order_id, p.order_id FROM shop.main.orders o JOIN shop.main.orders p ON o.order_id = p.order_id ORDER BY 1 LIMIT 1", [[1, 1]]),
        ("SELECT nope FROM shop.main.orders", "error"),
    ]
    for statement, expect in statements:
        r = sql(ana, statement)
        shown = r["result"]["rows"][:4] if r["state"] == "succeeded" else r["error"][:160]
        print(f"    [{r['state']}] {statement[:110]}\n        -> {shown}")
        if expect == "error" or expect == "gap":
            continue
        if r["state"] != "succeeded" or (expect is not None and r["result"]["rows"] != expect):
            failures.append(statement)

    refused_code, refused = call("POST", f"{S}/sql/statements", ana, {"sql": "SELECT * FROM read_csv('/etc/passwd')", "wait_s": 5}, ok=(400,))
    step(f"a statement that reads a file is refused before it reaches compute ({refused_code})")

    # A whole result, as an Arrow stream beside the data and as Parquet in a person's volume.
    many = ", ".join(f"shop.main.orders t{i}" for i in range(6))
    big = sql(ana, f"SELECT t0.order_id, t0.region, t0.amount FROM {many}", export=True)
    if big["state"] != "succeeded":
        failures.append("export: " + big["error"])
    else:
        kept = big["result"]["export"]
        _, link = call("GET", f"{S}/runs/{big['id']}/result", ana)
        check = subprocess.run([PY, "-I", "-c", "import sys, urllib.request, pyarrow.ipc as ipc\nt = ipc.open_stream(urllib.request.urlopen(sys.argv[1])).read_all()\nprint(t.num_rows, t.column_names)", link["url"]],
                               capture_output=True, text=True)
        step(f"a whole result as an Arrow stream: {kept}, read back from the signed address: {check.stdout.strip() or check.stderr[-200:]}")
        if check.stdout.strip() != f"{5 ** 6} ['order_id', 'region', 'amount']":
            failures.append("the Arrow export")
    home = mk("volume", shop_main, "agent_files")
    saved = sql(ana, f"SELECT t0.order_id, t0.region, t0.amount FROM {many}", save={"volume": home, "thread": "t1"})
    if saved["state"] != "succeeded" or saved["result"]["export"]["format"] != "parquet" or len(saved["result"]["rows"]) != 20:
        failures.append("the Parquet save: " + json.dumps({k: saved.get(k) for k in ("state", "error")}))
    else:
        step(f"a whole result saved as Parquet in a volume: {saved['result']['export']}")

    # Row filters and column masks, written by the server into the statement, run on Polars SQL.
    bob_id = "user:" + subject(bob)
    call("PUT", f"{S}/members", ana, {"principal": bob_id, "role": "user"})
    call("PUT", f"{S}/entitlements", ana, {"principal": bob_id, "entitlement": "sql-access"})
    call("PUT", f"{S}/securables/{shop}/grants", ana, {"principal": bob_id, "role": "reader"})
    call("PUT", f"{S}/securables/{orders}/policy", ana, {"row_filter": "region = 'north' OR in_group('finance')",
                                                          "masks": {"email": "regexp_replace(email, '^[^@]+', '***')"}})
    r = sql(bob, "SELECT order_id, region, email FROM shop.main.orders ORDER BY order_id")
    step(f"bob, through the table's rules: {r['state']} {r['result']['rows'] if r['state'] == 'succeeded' else r['error']}")
    if r["state"] != "succeeded" or r["result"]["rows"] != [[1, "north", "***@x.io"], [3, "north", "***@x.io"]]:
        failures.append("rules")
    r = sql(ana, "SELECT count(*) FROM shop.main.orders")
    step(f"ana manages the table and reads it whole: {r['result']['rows'] if r['state'] == 'succeeded' else r['error']}")

    log = open(f"{work}/agent/nanook/" + next(f for f in os.listdir(f"{work}/agent/nanook") if f.endswith(".log"))).read()
    step(f"the helper's log has {len(log.splitlines())} lines; secrets in it: {any(s in log for s in (open(os.environ['LOAMZ_NANOOK_CLIENT_SECRET_FILE']).read().strip(), 'loamz-dev-only'))}")
finally:
    stop()
print("FAILED: " + "; ".join(failures) if failures else "all statements that must work did", flush=True)
sys.exit(1 if failures else 0)
