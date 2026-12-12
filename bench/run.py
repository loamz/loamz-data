#!/usr/bin/env python3
"""The query path benchmark (proposal 0001, task 1): the same five queries on one Iceberg table, three ways in, all on Polars.

  direct   Polars reads the table straight from the bucket with the bucket's own key: the best case, no governance, no catalog.
  catalog  Polars reads the table loaded through the Loamz Data REST catalog (pyiceberg): the catalog's round trips, and the data read
           with vended credentials limited to the table's folder.
  machine  a SQL statement through the API, run by a compute agent on Polars Nanook (what a person in the SQL editor gets).

Each query runs three times per way: the first is cold (a new process for direct and catalog; the Nanook compute is already warm), the
best of the rest is warm. Needs the dev stack (deploy/dev/compose.yml), the binaries (LOAMZ_BIN_DIR, default target/release), the
sandbox pieces, a Ray head (`ray start --head`) and the agent's Nanook settings (LOAMZ_NANOOK_PROVIDER, LOAMZ_NANOOK_PYTHON, and the rest
in CLAUDE.md); LOAMZ_NANOOK_PYTHON (polars, pyiceberg) also loads the data and runs the direct and catalog ways.
The data is the real NYC yellow taxi trips (the TLC's public Parquet files, about 60 MB and 3 million trips a month), so it has real
skew, nulls and strings. Nothing here is a promise: it is the number every change to the query path has to beat.

  bench/run.py [months]         default 3 (January to March 2025); results go to bench/results/<date>.json and are printed as a table
"""
import json, os, signal, subprocess, sys, tempfile, time, urllib.error, urllib.request

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
MONTHS = int(sys.argv[1]) if len(sys.argv) > 1 and sys.argv[1].isdigit() else 3
BIN_DIR = os.path.join(ROOT, os.environ.get("LOAMZ_BIN_DIR", "target/release"))
TLC = "https://d37ci6vzurychx.cloudfront.net"
API = "http://127.0.0.1:18060"
S3, BAO = "http://127.0.0.1:9000", "http://127.0.0.1:8200"
if not os.environ.get("LOAMZ_NANOOK_PROVIDER") or not os.environ.get("LOAMZ_NANOOK_PYTHON"):
    sys.exit("set the agent's Nanook settings (LOAMZ_NANOOK_PROVIDER, LOAMZ_NANOOK_PYTHON, ...): the machine way runs on Polars Nanook")
PY = os.environ["LOAMZ_NANOOK_PYTHON"]
work = tempfile.mkdtemp(prefix="loamz-bench-")
procs = []

QUERIES = {
    "point": "SELECT * FROM {t} WHERE id = {mid}",
    "filtered_agg": "SELECT avg(fare), count(*) FROM {t} WHERE zone = 132 AND pickup_ts >= TIMESTAMP '2025-02-05'",
    "group_by": "SELECT zone, count(*) AS trips, sum(fare) AS fare FROM {t} GROUP BY zone ORDER BY fare DESC LIMIT 10",
    "join": "SELECT z.borough, count(*) AS trips, avg(t.tip) AS tip FROM {t} t JOIN {z} z ON t.zone = z.zone GROUP BY z.borough ORDER BY trips DESC",
    "full_scan": "SELECT count(*), sum(fare), max(distance), avg(passengers) FROM {t}",
}

# The table: real NYC taxi trips, written through the catalog the way any pyiceberg client would (the catalog vends the credentials).
LOAD = r"""
import datetime, json, sys
import polars as pl
from pyiceberg.catalog import load_catalog
req = json.load(sys.stdin)
cat = load_catalog("lz", type="rest", uri=req["uri"], warehouse="bench", token=req["token"])
old = pl.CompatLevel.oldest()
zones = pl.read_csv(req["zones"]).select(pl.col("LocationID").cast(pl.Int32).alias("zone"), pl.col("Borough").alias("borough"))
cat.create_table("main.zones", schema=zones.to_arrow(compat_level=old).schema).append(zones.to_arrow(compat_level=old))
trips = (pl.concat([pl.read_parquet(f) for f in req["files"]], how="diagonal_relaxed")
         .filter(pl.col("tpep_pickup_datetime") >= datetime.datetime(2025, 1, 1))
         .select(pl.int_range(1, pl.len() + 1, dtype=pl.Int64).alias("id"), pl.col("tpep_pickup_datetime").cast(pl.Datetime("us")).alias("pickup_ts"),
                 pl.col("PULocationID").cast(pl.Int32).alias("zone"), pl.col("passenger_count").cast(pl.Int32).alias("passengers"),
                 pl.col("trip_distance").cast(pl.Float64).alias("distance"), pl.col("fare_amount").cast(pl.Float64).alias("fare"),
                 pl.col("tip_amount").cast(pl.Float64).alias("tip")))
cat.create_table("main.trips", schema=trips.to_arrow(compat_level=old).schema).append(trips.to_arrow(compat_level=old))
print(trips.height)
"""

# One way's tables in a Polars SQLContext: `direct` from the metadata file with the bucket's key, `catalog` loaded through the catalog.
OPEN = r"""
import json, sys, time
import polars as pl
req = json.loads(sys.argv[1])
ctx = pl.SQLContext()
if req["way"] == "direct":
    key = {"s3.endpoint": req["s3"], "s3.access-key-id": "loamz-dev", "s3.secret-access-key": "loamz-dev-only", "s3.region": "us-east-1",
           "s3.force-virtual-addressing": "false", "aws_allow_http": "true"}
    ctx.register("trips", pl.scan_iceberg(req["location"], storage_options=key))
else:
    from pyiceberg.catalog import load_catalog
    cat = load_catalog("lz", type="rest", uri=req["uri"], warehouse="bench", token=req["token"])
    ctx.register("trips", pl.scan_iceberg(cat.load_table("main.trips")))
    ctx.register("zones", pl.scan_iceberg(cat.load_table("main.zones")))
times, frame = [], pl.DataFrame()
for _ in range(req["repeat"]):
    t = time.perf_counter(); frame = ctx.execute(req["sql"]).collect(); times.append(round(time.perf_counter() - t, 3))
first = frame.item(0, 0) if frame.height and frame.width else None
print(json.dumps({"times": times, "rows": frame.height, "first": first if isinstance(first, int) else None}))
"""


def token(who):
    return subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), who], text=True).strip()


def call(method, path, tok, body=None, ok=(200, 201, 202, 204)):
    req = urllib.request.Request(API + path, data=json.dumps(body).encode() if body is not None else None, method=method,
                                 headers={"Authorization": "Bearer " + tok, **({"Content-Type": "application/json"} if body is not None else {})})
    try:
        with urllib.request.urlopen(req, timeout=300) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw and r.headers.get("Content-Type", "").startswith("application/json") else raw)
    except urllib.error.HTTPError as e:
        out = e.read()
        if e.code in ok:
            return e.code, out
        sys.exit(f"{method} {path} -> {e.code}: {out[:300]!r}")


def polars(code, *args, stdin=None):
    r = subprocess.run([PY, "-I", "-c", code, *args], input=stdin, capture_output=True, text=True)
    if r.returncode:
        sys.exit("Polars failed: " + r.stderr[-600:])
    return r.stdout.strip().splitlines()[-1]


def stop():
    for p in procs:
        p.send_signal(signal.SIGTERM)
    for p in procs:
        try:
            p.wait(20)  # the agent asks its Nanook helper to stop the cluster it started
        except subprocess.TimeoutExpired:
            p.kill()


results = {"engine": "polars"}
try:
    os.makedirs(work + "/bao")
    open(work + "/bao/token", "w").write("loamz-dev-only")
    urllib.request.urlopen(urllib.request.Request(BAO + "/v1/secret/data/loamz-data/bucket", method="POST", headers={"X-Vault-Token": "loamz-dev-only"},
                           data=json.dumps({"data": {"key_id": "loamz-dev", "secret": "loamz-dev-only"}}).encode())).read()
    env = {**os.environ, "LOAMZ_DATA_LISTEN": "127.0.0.1:18060", "LOAMZ_DATA_DATABASE_URL": f"sqlite:{work}/d.db?mode=rwc", "LOAMZ_DATA_BUCKET": "loamz-data",
           "LOAMZ_DATA_BUCKET_ENDPOINT": S3, "LOAMZ_DATA_BUCKET_KEY_ID_REF": "loamz-data/bucket#key_id", "LOAMZ_DATA_BUCKET_SECRET_REF": "loamz-data/bucket#secret",
           "LOAMZ_DATA_BUCKET_STS_ENDPOINT": S3, "LOAMZ_DATA_OPENBAO_ADDR": BAO, "LOAMZ_DATA_OPENBAO_TOKEN_FILE": work + "/bao/token",
           "LOAMZ_DATA_STORAGE_ALLOW_PRIVATE": "true", "LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV": "true",
           "LOAMZ_DATA_OIDC_ISSUER": "http://127.0.0.1:8082/realms/loamz"}
    procs.append(subprocess.Popen([os.path.join(BIN_DIR, "loamz-data"), "serve"], env=env, stdout=open(f"{work}/server.log", "w"), stderr=subprocess.STDOUT))
    for _ in range(100):
        try:
            urllib.request.urlopen(API + "/readyz", timeout=1)
            break
        except Exception:  # noqa: BLE001
            time.sleep(0.1)
    ana = token("ana")
    org = next(o["id"] for o in call("GET", "/api/v1/me", ana)[1]["orgs"] if o["alias"] == "acme")
    call("POST", f"/api/v1/orgs/{org}/account", ana, {}, ok=(201, 409))
    call("POST", f"/api/v1/orgs/{org}/workspaces", ana, {"name": "Bench"}, ok=(201, 409))
    ws = next(w["id"] for w in call("GET", f"/api/v1/orgs/{org}/workspaces", ana)[1]["items"] if w["name"] == "Bench")
    S = f"/api/v1/workspaces/{ws}"
    mk = lambda kind, parent, name: call("POST", f"{S}/securables", ana, {"kind": kind, "parent_id": parent, "name": name})[1]["id"]
    cat = mk("catalog", "", "bench"); mk("schema", cat, "main")
    ICE = f"{API}{S}/iceberg"

    t0 = time.perf_counter()
    files = [f"{TLC}/trip-data/yellow_tripdata_2025-{m:02d}.parquet" for m in range(1, MONTHS + 1)]
    ROWS = int(polars(LOAD, stdin=json.dumps({"uri": ICE, "token": ana, "zones": f"{TLC}/misc/taxi_zone_lookup.csv", "files": files})))
    results["load_seconds"] = round(time.perf_counter() - t0, 1)
    print(f"  loaded {ROWS:,} real trips ({MONTHS} months) through the catalog in {results['load_seconds']} s", flush=True)
    location = call("GET", f"{S}/iceberg/v1/bench/namespaces/main/tables/trips", ana)[1]["metadata-location"]
    results["rows"] = ROWS
    mid = ROWS * 2 // 3

    def sql(name, t, z):
        return QUERIES[name].format(t=t, z=z, mid=mid)

    def way(name, sql_text, repeat):
        req = {"way": name, "sql": sql_text, "repeat": repeat, "s3": S3, "location": location, "uri": ICE, "token": ana}
        return json.loads(polars(OPEN, json.dumps(req)))

    # Before timing anything: every way must see every row, or the numbers mean nothing.
    for name in ("direct", "catalog"):
        got = way(name, "SELECT count(*) FROM trips", 1)["first"]
        if got != ROWS:
            sys.exit(f"{name} sees {got} rows, not {ROWS:,}")
    print(f"  direct and catalog both see all {ROWS:,} rows", flush=True)

    # direct and catalog: one process per query (cold first, then warm repeats in the same process)
    for name in ("direct", "catalog"):
        results[name] = {}
        for q in QUERIES:
            if name == "direct" and q == "join":
                continue  # the zones table's location is only known through the catalog; direct reads one table
            r = way(name, sql(q, "trips", "zones"), 3)
            results[name][q] = {"cold": r["times"][0], "warm": min(r["times"][1:]), "rows_returned": r["rows"]}
            print(f"  {name:8} {q:13} cold {r['times'][0]:6.2f}s  warm {min(r['times'][1:]):6.2f}s", flush=True)

    # machine: a compute agent connects out and runs each statement on its warm Nanook compute
    _, t = call("POST", f"{S}/compute/targets", ana, {"name": "bench-machine", "max_memory_mb": 4096, "max_cpu_millis": 4000})
    open(work + "/agent.secret", "w").write(t["secret"]); os.chmod(work + "/agent.secret", 0o600)
    cache = os.path.expanduser("~/.cache/loamz")
    procs.append(subprocess.Popen([os.path.join(BIN_DIR, "loamz-runner"), "agent"], stdout=open(f"{work}/agent.log", "w"), stderr=subprocess.STDOUT,
                                  env={**os.environ, "LOAMZ_DATA_URL": API, "LOAMZ_AGENT_SECRET_FILE": work + "/agent.secret", "LOAMZ_RUNSC": f"{cache}/runsc",
                                       "LOAMZ_ROOTFS": f"{cache}/rootfs", "LOAMZ_WORK": work + "/agent", "LOAMZ_PLATFORM": os.environ.get("LOAMZ_PLATFORM", "ptrace")}))
    for _ in range(150):
        time.sleep(0.2)
        if call("GET", f"{S}/compute/targets", ana)[1]["items"][0]["online"]:
            break
    results["machine"] = {}
    t = time.perf_counter()
    _, r = call("POST", f"{S}/sql/statements", ana, {"sql": "SELECT count(*) FROM bench.main.trips", "wait_s": 300})
    if r["state"] != "succeeded" or int(r["result"]["rows"][0][0]) != ROWS:
        sys.exit(f"the machine does not see all {ROWS:,} rows: {r['state']} {r.get('error')} {r.get('result')}")
    results["machine_start_seconds"] = round(time.perf_counter() - t, 1)
    print(f"  the machine sees all {ROWS:,} rows (its Nanook compute started in {results['machine_start_seconds']} s)", flush=True)
    for name in QUERIES:
        runs = []
        for _ in range(3):
            t = time.perf_counter()
            _, r = call("POST", f"{S}/sql/statements", ana, {"sql": sql(name, "bench.main.trips", "bench.main.zones"), "wait_s": 120})
            if r["state"] != "succeeded":
                sys.exit(f"{name} on the machine: {r['state']} {r.get('error')}")
            runs.append({"total": round(time.perf_counter() - t, 3), "queued_ms": r.get("queued_ms"), "run_ms": r.get("run_ms"), "engine": (r.get("result") or {}).get("stats")})
        best = min(runs, key=lambda x: x["total"])
        results["machine"][name] = {"cold": runs[0]["total"], "warm": best["total"], "queued_ms": best["queued_ms"], "run_ms": best["run_ms"], "engine": best["engine"]}
        print(f"  machine  {name:13} first {runs[0]['total']:6.2f}s  best {best['total']:6.2f}s  (queued {best['queued_ms']} ms, ran {best['run_ms']} ms, engine {best['engine']})", flush=True)
    call("DELETE", f"{S}/securables/{cat}", ana)
    time.sleep(4)
finally:
    stop()

os.makedirs(os.path.join(os.path.dirname(__file__), "results"), exist_ok=True)
out = os.path.join(os.path.dirname(__file__), "results", time.strftime("%Y-%m-%d") + ".json")
json.dump(results, open(out, "w"), indent=2)
print("\n| query | direct cold | direct warm | catalog cold | catalog warm | machine |\n|---|--:|--:|--:|--:|--:|")
for name in QUERIES:
    d, c, m = (results.get(w, {}).get(name) for w in ("direct", "catalog", "machine"))
    f = lambda x, k: "n/a" if not x else f"{x[k]:.2f} s"
    print(f"| {name} | {f(d, 'cold')} | {f(d, 'warm')} | {f(c, 'cold')} | {f(c, 'warm')} | {f(m, 'warm')} |")
print("\nwrote", out)
