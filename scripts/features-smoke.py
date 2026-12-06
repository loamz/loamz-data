#!/usr/bin/env python3
"""The feature store for real, end to end: its own server (a fresh database, free ports), a compute agent whose sandbox is gVisor and has Feast,
Iceberg tables in the dev RustFS, and a throwaway database on the dev PostgreSQL standing for the customer's online store.

It makes source tables and feature views, runs a point-in-time join and checks every row of the result against the same join computed here (the
check that matters: no value from after a row's time is ever in it, and no training row is lost), materializes into the online store and reads the
values back through the API, measures `/features/online` for 100 keys, does the same over TLS with a throwaway PostgreSQL that has its own
certificate authority (and shows an untrusted or wrongly named certificate is refused), shows that bob, who has no grant, gets 404 everywhere,
and drops a view.

Needs the dev containers up (docker compose -f deploy/dev/compose.yml up -d: Keycloak, OpenBao, RustFS, PostgreSQL), `python3 deploy/dev/seed.py`
run once, uv (it runs scripts/iceberg_seed.py), gVisor (scripts/fetch-runsc.sh), `openssl`, the docker image postgres:17-alpine, and a
sandbox filesystem that has Feast:

  server/runner/rootfs/build.sh ~/.cache/loamz/rootfs-features
  scripts/heavy.sh make worker
  scripts/heavy.sh scripts/features-smoke.py      LOAMZ_BIN_DIR=<folder with loamz-data and loamz-runner>  (default target/debug)
                                                  LOAMZ_ROOTFS=<sandbox filesystem>  (default ~/.cache/loamz/rootfs-features)
                                                  LOAMZ_PLATFORM=ptrace (default; rootless machines)  KEEP_RUN=1 keeps the run folder

The dev stack's server and ports are not touched. Standard library only."""
import json
import os
import random
import shutil
import signal
import socket
import statistics
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from datetime import datetime, timedelta, timezone

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
CACHE = os.path.expanduser("~/.cache/loamz")
BIN = os.path.join(ROOT, os.environ.get("LOAMZ_BIN_DIR", "target/debug"))
ROOTFS = os.path.expanduser(os.environ.get("LOAMZ_ROOTFS", f"{CACHE}/rootfs-features"))
WORKER = os.environ.get("LOAMZ_WORKER_BIN", os.path.join(ROOT, "target/release/loamz-worker"))
SEED = ["uv", "run", "--quiet", "--script", os.path.join(ROOT, "scripts/iceberg_seed.py")]
BAO, S3 = "http://127.0.0.1:8200", "http://127.0.0.1:9000"
PG_HOST, PG_PORT, PG_USER, PG_PASS = "127.0.0.1", 55434, "data", "data-dev-only"
ONLINE_DB = f"features_smoke_{os.getpid()}"
TLS_NAME, TLS_PASS = f"loamz-features-tls-{os.getpid()}", "tls-smoke-only"
UTC = timezone.utc


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


API_PORT, FLIGHT_PORT = free_port(), free_port()
API = f"http://127.0.0.1:{API_PORT}"
work = tempfile.mkdtemp(prefix="loamz-features-smoke-")
procs: list[subprocess.Popen] = []


def step(msg):
    print(f"  {msg}", flush=True)


def fail(msg):
    for name in ("server", "agent"):
        path = f"{work}/{name}.log"
        if os.path.exists(path):
            print(f"--- {name}.log (end)\n{open(path).read()[-2000:]}", file=sys.stderr)
    sys.exit(f"FAIL: {msg}")


def common_root():
    common = subprocess.check_output(["git", "-C", ROOT, "rev-parse", "--git-common-dir"], text=True).strip()
    return os.path.abspath(os.path.join(ROOT, common, ".."))


def token(who):
    env = dict(os.environ)
    if not env.get("LOAMZ_DEV_ACCOUNTS"):
        local = os.path.join(ROOT, ".dev/accounts.json")
        env["LOAMZ_DEV_ACCOUNTS"] = local if os.path.exists(local) else os.path.join(common_root(), ".dev/accounts.json")
    return subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), who], text=True, env=env).strip()


def call(method, path, tok, body=None, ok=(200, 201, 202, 204)):
    data = json.dumps(body).encode() if body is not None else None
    headers = {"Authorization": "Bearer " + tok, **({"Content-Type": "application/json"} if body is not None else {})}
    try:
        with urllib.request.urlopen(urllib.request.Request(API + path, data=data, method=method, headers=headers), timeout=120) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw and r.headers.get("Content-Type", "").startswith("application/json") else raw)
    except urllib.error.HTTPError as e:
        out = e.read()
        if e.code in ok:
            return e.code, out
        fail(f"{method} {path} -> {e.code}: {out[:400]!r}")


def pg(db, sql):
    cmd = ["docker", "compose", "-f", os.path.join(common_root(), "deploy/dev/compose.yml"), "exec", "-T", "postgres", "psql", "-U", PG_USER, "-d", db, "-tAc", sql]
    return subprocess.check_output(cmd, text=True).strip()


def start_tls_postgres(port):
    """A PostgreSQL of its own that speaks TLS, with a certificate for the name `localhost` only, from a certificate authority made here."""
    certs = f"{work}/certs"
    os.makedirs(certs, exist_ok=True)

    def openssl(*args):
        subprocess.run(["openssl", *args], check=True, capture_output=True, cwd=certs)

    openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", "/CN=smoke-ca", "-addext", "basicConstraints=critical,CA:TRUE",
            "-addext", "keyUsage=critical,keyCertSign", "-keyout", "ca.key", "-out", "ca.crt")
    openssl("req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=localhost", "-keyout", "server.key", "-out", "server.csr")
    open(f"{certs}/ext.cnf", "w").write("subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n")
    openssl("x509", "-req", "-in", "server.csr", "-CA", "ca.crt", "-CAkey", "ca.key", "-CAcreateserial", "-days", "1", "-extfile", "ext.cnf", "-out", "server.crt")
    start = ("cp /certs/server.crt /certs/server.key /tmp/ && chown postgres /tmp/server.crt /tmp/server.key && chmod 600 /tmp/server.key && "
             "exec docker-entrypoint.sh postgres -c ssl=on -c ssl_cert_file=/tmp/server.crt -c ssl_key_file=/tmp/server.key")
    subprocess.run(["docker", "run", "-d", "--rm", "--name", TLS_NAME, "-p", f"127.0.0.1:{port}:5432", "-e", f"POSTGRES_PASSWORD={TLS_PASS}",
                    "-v", f"{certs}:/certs:ro", "--entrypoint", "sh", "postgres:17-alpine", "-c", start], check=True, capture_output=True)
    for _ in range(120):
        if subprocess.run(["docker", "exec", TLS_NAME, "pg_isready", "-h", "127.0.0.1"], capture_output=True).returncode == 0:
            return open(f"{certs}/ca.crt").read()
        time.sleep(0.5)
    fail("the TLS PostgreSQL did not start")


def iso(t):
    return t.strftime("%Y-%m-%d %H:%M:%S.%f+00:00")


def ms(t):
    return int(t.timestamp() * 1000)


def us(t):
    return (t - datetime(1970, 1, 1, tzinfo=UTC)) // timedelta(microseconds=1)


# ---- the data: events and orders over twenty days, and training rows at random times -----------------------------------------------
NOW = datetime.now(UTC).replace(microsecond=0)
random.seed(17)
EVENTS, seen = [], set()
for n in range(1500):
    user, at = random.randrange(30), NOW - timedelta(minutes=random.randrange(60, 60 * 24 * 20))
    if (user, at) in seen:
        continue
    seen.add((user, at))
    EVENTS.append((user, at, n, None if n % 17 == 0 else n / 2))
EVENTS.append((900, NOW - timedelta(days=60), 4242, 1.0))  # older than the view's ttl
ORDERS, seen = [], set()
for n in range(600):
    user, shop, at = random.randrange(30), random.choice(["north", "south"]), NOW - timedelta(minutes=random.randrange(60, 60 * 24 * 20))
    if (user, shop, at) not in seen:
        seen.add((user, shop, at))
        ORDERS.append((user, shop, at, float(n)))
LABELS = [(random.randrange(33), random.choice(["north", "south"]), NOW - timedelta(minutes=random.randrange(0, 60 * 24 * 24))) for _ in range(300)]
edge = EVENTS[0]
LABELS += [(edge[0], "north", edge[1]), (edge[0], "north", edge[1]),  # exactly at an event, twice over (two rows, one time)
           (edge[0], "south", edge[1]), (edge[0], "north", edge[1] - timedelta(microseconds=1))]
LABELS = [(i, *row) for i, row in enumerate(LABELS)]
LABELS.append((len(LABELS), None, "north", NOW))  # a row with no key: kept, with nothing joined
LABELS.append((len(LABELS), edge[0], None, edge[1]))  # one view can still match when another view's key is missing
TTL = timedelta(hours=48)


def latest(rows, keys, when, ttl):
    """The newest row for these keys at or before `when` (and within `ttl` of it): what a point-in-time join must give."""
    found = [r for r in rows if r[: len(keys)] == keys and r[len(keys)] <= when and (ttl is None or r[len(keys)] >= when - ttl)]
    return max(found, key=lambda r: r[len(keys)]) if found else None


def seed(ws_path, tok, table, columns, rows):
    done = subprocess.run([*SEED, API + ws_path + "/iceberg", "ml", f"fs.{table}", columns],
                          input=json.dumps(rows), text=True, capture_output=True, env={**os.environ, "LZ_TOKEN": tok})
    if done.returncode:
        fail(f"seeding {table}: {done.stderr[-600:]}")


def main():
    if not os.path.isdir(os.path.join(ROOTFS, "opt/feast/feast")):
        sys.exit(f"{ROOTFS} has no Feast: build it with server/runner/rootfs/build.sh {ROOTFS}")
    if not os.path.isfile(WORKER):
        sys.exit(f"{WORKER} is missing: build it with scripts/heavy.sh make worker")
    step(f"sandbox filesystem {ROOTFS}: {open(os.path.join(ROOTFS, 'opt/feast-versions.txt')).read().split('feast==')[1].split()[0]} (Feast)")
    pg("data", f"CREATE DATABASE {ONLINE_DB}")
    os.makedirs(f"{work}/bao", exist_ok=True)
    os.makedirs(f"{work}/agent", exist_ok=True)
    open(f"{work}/bao/token", "w").write("loamz-dev-only")
    urllib.request.urlopen(urllib.request.Request(BAO + "/v1/secret/data/loamz-data/bucket", data=json.dumps({"data": {"key_id": "loamz-dev", "secret": "loamz-dev-only"}}).encode(),
                                                  headers={"X-Vault-Token": "loamz-dev-only"}, method="POST")).read()
    env = {**os.environ, "LOAMZ_DATA_LISTEN": f"127.0.0.1:{API_PORT}", "LOAMZ_DATA_FLIGHT_LISTEN": f"127.0.0.1:{FLIGHT_PORT}", "LOAMZ_DATA_DATABASE_URL": f"sqlite:{work}/d.db?mode=rwc",
           "LOAMZ_DATA_BUCKET": "loamz-data", "LOAMZ_DATA_BUCKET_ENDPOINT": S3, "LOAMZ_DATA_BUCKET_STS_ENDPOINT": S3, "LOAMZ_DATA_BUCKET_KEY_ID_REF": "loamz-data/bucket#key_id",
           "LOAMZ_DATA_BUCKET_SECRET_REF": "loamz-data/bucket#secret", "LOAMZ_DATA_OPENBAO_ADDR": BAO, "LOAMZ_DATA_OPENBAO_TOKEN_FILE": f"{work}/bao/token",
           "LOAMZ_DATA_OIDC_ISSUER": "http://127.0.0.1:8082/realms/loamz", "LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV": "true", "LOAMZ_DATA_STORAGE_ALLOW_PRIVATE": "true",
           "LOAMZ_DATA_RATE_LIMIT_PER_MINUTE": "100000", "LOAMZ_DATA_RATE_LIMIT_BURST": "5000"}
    procs.append(subprocess.Popen([f"{BIN}/loamz-data", "serve"], env=env, stdout=open(f"{work}/server.log", "w"), stderr=subprocess.STDOUT))
    for _ in range(200):
        try:
            urllib.request.urlopen(API + "/readyz", timeout=1)
            break
        except Exception:  # noqa: BLE001
            time.sleep(0.1)
    else:
        fail("the server did not become ready")

    ana, bob = token("ana"), token("bob")
    _, me = call("GET", "/api/v1/me", ana)
    org = next(o["id"] for o in me["orgs"] if o["alias"] == "acme")
    call("POST", f"/api/v1/orgs/{org}/account", ana, {}, ok=(201, 409))
    call("POST", f"/api/v1/orgs/{org}/workspaces", ana, {"name": "Smoke"}, ok=(201, 409))
    ws = next(x["id"] for x in call("GET", f"/api/v1/orgs/{org}/workspaces", ana)[1]["items"] if x["name"] == "Smoke")
    S = f"/api/v1/workspaces/{ws}"
    # Give bob SQL access so the SQL check reaches table authorization; he has no grants on the objects.
    bob_id = call("GET", "/api/v1/me", bob)[1]["subject"]
    call("PUT", f"{S}/members", ana, {"principal": f"user:{bob_id}", "role": "user"})
    call("PUT", f"{S}/entitlements", ana, {"principal": f"user:{bob_id}", "entitlement": "sql-access"})

    def mk(kind, parent, name, definition=None):
        body = {"kind": kind, "parent_id": parent, "name": name, **({"definition": definition} if definition else {})}
        return call("POST", f"{S}/securables", ana, body)[1]["id"]

    catalog = mk("catalog", "", "ml")
    schema = mk("schema", catalog, "fs")
    seed(S, ana, "events", "user_id BIGINT, event_ts TIMESTAMPTZ, clicks BIGINT, score DOUBLE", [[u, iso(t), c, s] for u, t, c, s in EVENTS])
    seed(S, ana, "orders", "user_id BIGINT, shop VARCHAR, ordered_at TIMESTAMPTZ, spend DOUBLE", [[u, shop, iso(t), v] for u, shop, t, v in ORDERS])
    seed(S, ana, "labels", "row_id BIGINT, user_id BIGINT, shop VARCHAR, seen_at TIMESTAMPTZ", [[i, u, shop, iso(t)] for i, u, shop, t in LABELS])
    step(f"source tables in ml.fs: {len(EVENTS)} events, {len(ORDERS)} orders; {len(LABELS)} training rows")

    _, target = call("POST", f"{S}/compute/targets", ana, {"name": "this-machine", "max_memory_mb": 4096, "max_cpu_millis": 2000})
    open(f"{work}/agent.secret", "w").write(target["secret"])
    os.chmod(f"{work}/agent.secret", 0o600)
    aenv = {**os.environ, "LOAMZ_DATA_URL": API, "LOAMZ_AGENT_SECRET_FILE": f"{work}/agent.secret", "LOAMZ_RUNSC": f"{CACHE}/runsc", "LOAMZ_ROOTFS": ROOTFS, "LOAMZ_WORKER_BIN": WORKER,
            "LOAMZ_WORK": f"{work}/agent", "LOAMZ_PLATFORM": os.environ.get("LOAMZ_PLATFORM", "ptrace"), "LOAMZ_ROOTLESS": "1"}
    procs.append(subprocess.Popen([f"{BIN}/loamz-runner", "agent"], env=aenv, stdout=open(f"{work}/agent.log", "w"), stderr=subprocess.STDOUT))
    for _ in range(150):
        time.sleep(0.2)
        if call("GET", f"{S}/compute/targets", ana)[1]["items"][0]["online"]:
            break
    else:
        fail("the compute agent did not come online")
    step("the agent connected out and the compute is online (gVisor)")

    call("POST", f"{S}/connections", ana, {"name": "features_pg", "kind": "postgres", "host": PG_HOST, "port": PG_PORT, "database": ONLINE_DB, "username": PG_USER,
                                           "password": PG_PASS, "tls_mode": "disable", "allowed_hosts": [PG_HOST]})

    stats = mk("feature_view", schema, "user_stats", {"entities": [{"name": "user", "key": "user_id", "type": "int64"}], "source": "ml.fs.events", "timestamp": "event_ts",
                                                      "features": [{"name": "clicks", "type": "int64"}, {"name": "score", "type": "float64"}], "ttl_hours": 48,
                                                      "online": True, "connection": "features_pg"})
    # Two keys, written in an order that is not alphabetical.
    spend = mk("feature_view", schema, "shop_spend", {"entities": [{"name": "user", "key": "user_id", "type": "int64"}, {"name": "shop", "key": "shop", "type": "string"}],
                                                      "source": "ml.fs.orders", "timestamp": "ordered_at", "features": [{"name": "spend", "type": "float64"}],
                                                      "online": True, "connection": "features_pg"})
    step("feature views ml.fs.user_stats (ttl 48 h) and ml.fs.shop_spend (two keys, no ttl), both online")

    def wait(run_id, what, seconds=300):
        t0 = time.time()
        while time.time() - t0 < seconds:
            run = call("GET", f"{S}/runs/{run_id}", ana)[1]
            if run["state"] not in ("queued", "running"):
                if run["state"] != "succeeded":
                    fail(f"{what}: {run['state']}: {run.get('error')}\nstdout: {run.get('stdout', '')[-1000:]}\nstderr: {run.get('stderr', '')[-3000:]}")
                step(f"{what}: succeeded in {time.time() - t0:.1f} s: {run['stdout'].strip().splitlines()[-1]}")
                return run
            time.sleep(0.5)
        fail(f"{what}: did not end")

    def sql(statement):
        _, run = call("POST", f"{S}/sql/statements", ana, {"sql": statement, "wait_s": 60, "limit": 10000}, ok=(200, 202))
        while run["state"] in ("queued", "running"):
            time.sleep(0.5)
            run = call("GET", f"{S}/runs/{run['id']}", ana)[1]
        if run["state"] != "succeeded":
            fail(f"sql: {run}")
        return run["result"]["rows"]

    # ---- the point-in-time join ------------------------------------------------------------------------------------------------------
    _, queued = call("POST", f"{S}/features/historical", ana, {"entity_table": "ml.fs.labels", "timestamp": "seen_at", "views": ["ml.fs.user_stats", "ml.fs.shop_spend"], "output": "ml.fs.training"})
    wait(queued["id"], "point-in-time join (Feast in the sandbox) into ml.fs.training")
    rows = sql("SELECT row_id, user_id, shop, epoch_us(seen_at) AS at_us, user_stats__clicks, user_stats__score, shop_spend__spend FROM ml.fs.training ORDER BY row_id")
    if len(rows) != len(LABELS):
        fail(f"the result has {len(rows)} rows, the training table {len(LABELS)}")
    later_not_used = wrong = 0
    for (i, user, shop, at), row in zip(LABELS, rows):
        if [row[0], row[1], row[2], row[3]] != [i, user, shop, us(at)]:
            fail(f"row {i} changed: {row}")
        event = latest(EVENTS, (user,), at, TTL) if user is not None else None
        order = latest(ORDERS, (user, shop), at, None) if user is not None else None
        want = [event[2] if event else None, event[3] if event else None, order[3] if order else None]
        got = row[4:]
        if got != want:
            wrong += 1
            if wrong <= 5:
                print(f"    row {i} user {user} at {at}: got {got}, expected {want}", file=sys.stderr)
        later_not_used += any(e[0] == user and e[1] > at for e in EVENTS)
    if wrong:
        fail(f"{wrong} rows of the join differ from the point-in-time answer")
    matched = sum(r[4] is not None for r in rows)
    step(f"checked all {len(rows)} rows: no value from after a row's time, ttl kept, equal timestamps included, duplicate and keyless rows kept "
         f"({matched} rows have user_stats, {len(rows) - matched} have none; {later_not_used} rows had later events that were not used)")

    # ---- materialize and read online ---------------------------------------------------------------------------------------------------
    for view, name in ((stats, "user_stats"), (spend, "shop_spend")):
        _, queued = call("POST", f"{S}/features/{view}/materialize", ana, {})
        wait(queued["id"], f"materialize ml.fs.{name}")
    users = [*range(30), 900, 999]
    _, answer = call("POST", f"{S}/features/online", ana, {"views": ["ml.fs.user_stats"], "entities": [{"user_id": u} for u in users]})
    given = 0
    for user, row in zip(users, answer["rows"]):
        event = latest(EVENTS, (user,), datetime.now(UTC), TTL)
        want = [event[2] if event else None, event[3] if event else None]
        got = [row["ml.fs.user_stats.clicks"], row["ml.fs.user_stats.score"]]
        if got != want:
            fail(f"online user {user}: got {got}, expected {want}")
        given += want[0] is not None
    step(f"online user_stats for {len(users)} users matches the newest events ({given} with values; user 900 is older than the ttl and 999 unknown: null)")
    pairs = [(u, shop) for u in range(30) for shop in ("north", "south")]
    _, answer = call("POST", f"{S}/features/online", ana, {"views": ["ml.fs.shop_spend"], "entities": [{"user_id": u, "shop": shop} for u, shop in pairs]})
    for (user, shop), row in zip(pairs, answer["rows"]):
        order = latest(ORDERS, (user, shop), datetime.now(UTC), None)
        if row["ml.fs.shop_spend.spend"] != (order[3] if order else None):
            fail(f"online shop_spend {user} {shop}: {row}, expected {order}")
    step(f"online shop_spend (two keys) for {len(pairs)} pairs matches the newest orders")
    held = pg(ONLINE_DB, "SELECT table_schema || '.' || table_name FROM information_schema.tables WHERE table_schema NOT IN ('pg_catalog', 'information_schema')")
    if held != "loamz_features.online":
        fail(f"the customer's database has {held!r}")
    step("the customer's database holds one table, loamz_features.online")

    keys = [{"user_id": u} for u in range(100)]
    took = []
    for _ in range(200):
        t0 = time.perf_counter()
        call("POST", f"{S}/features/online", ana, {"views": ["ml.fs.user_stats"], "entities": keys})
        took.append((time.perf_counter() - t0) * 1000)
    took.sort()
    step(f"/features/online, 100 keys, 200 calls one after another over loopback: p50 {statistics.median(took):.1f} ms, p95 {took[int(len(took) * 0.95) - 1]:.1f} ms "
         f"({os.environ.get('LOAMZ_BUILD', 'debug')} build of the server)")

    _, history = call("GET", f"{S}/features/{stats}/runs", ana)
    assert {h["op"] for h in history["items"]} == {"materialize", "historical"}, history
    _, graph = call("GET", f"{S}/securables/{stats}/lineage?direction=both", ana)
    names = {n["id"]: n["path"] for n in graph["nodes"]}
    edges = sorted(f"{names[e['src']]} -> {names[e['dst']]}" for e in graph["edges"])
    assert "ml.fs.events -> ml.fs.user_stats" in edges and "ml.fs.user_stats -> ml.fs.training" in edges, edges
    step(f"history: {len(history['items'])} jobs; lineage: {', '.join(e for e in edges if 'user_stats' in e)}")

    # ---- the same over TLS, with the certificate checked by name -----------------------------------------------------------------------
    tls_port = free_port()
    ca = start_tls_postgres(tls_port)
    base = {"kind": "postgres", "host": "localhost", "port": tls_port, "database": "postgres", "username": "postgres", "password": TLS_PASS, "tls_mode": "require",
            "allowed_hosts": ["localhost", "127.0.0.1"]}
    definition = {"entities": [{"name": "user", "key": "user_id", "type": "int64"}], "source": "ml.fs.events", "timestamp": "event_ts",
                  "features": [{"name": "clicks", "type": "int64"}], "ttl_hours": 48, "online": True}
    for connection, change in (("tls_pg", {"ca_pem": ca}), ("tls_unknown_ca", {}), ("tls_wrong_name", {"ca_pem": ca, "host": "127.0.0.1"})):
        call("POST", f"{S}/connections", ana, {**base, "name": connection, **change})
        mk("feature_view", schema, connection + "_view", {**definition, "connection": connection})
    tls_view = next(v["id"] for v in call("GET", f"{S}/features", ana)[1]["items"] if v["name"] == "ml.fs.tls_pg_view")
    _, queued = call("POST", f"{S}/features/{tls_view}/materialize", ana, {})
    wait(queued["id"], "materialize over TLS through the egress door")
    _, answer = call("POST", f"{S}/features/online", ana, {"views": ["ml.fs.tls_pg_view"], "entities": [{"user_id": u} for u in range(30)]})
    for user, row in enumerate(answer["rows"]):
        event = latest(EVENTS, (user,), datetime.now(UTC), TTL)
        if row["ml.fs.tls_pg_view.clicks"] != (event[2] if event else None):
            fail(f"TLS online user {user}: {row}, expected {event}")
    secured = subprocess.check_output(["docker", "exec", TLS_NAME, "psql", "-U", "postgres", "-tAc",
                                       "SELECT DISTINCT s.ssl FROM pg_stat_activity a JOIN pg_stat_ssl s USING (pid) WHERE a.application_name = 'loamz-features'"], text=True).strip()
    if secured != "t":
        fail(f"the server's own connection is not over TLS: {secured!r}")
    step("over TLS: the online values match and PostgreSQL says the server's connection is encrypted (verified against the connection's CA, by name)")
    for connection, why in (("tls_unknown_ca", "a certificate from an unknown authority"), ("tls_wrong_name", "a certificate for another name")):
        code, body = call("POST", f"{S}/features/online", ana, {"views": [f"ml.fs.{connection}_view"], "entities": [{"user_id": 1}]}, ok=(200, 503))
        if code != 503:
            fail(f"{why} was accepted: {code} {body}")
        step(f"{why} is refused: 503 {json.loads(body)['detail']}")

    # ---- bob has nothing -----------------------------------------------------------------------------------------------------------------
    refused = [
        ("GET", f"{S}/features/{stats}", None),
        ("GET", f"{S}/features/{stats}/runs", None),
        ("GET", f"{S}/securables/{stats}", None),
        ("PUT", f"{S}/features/{stats}", {"entities": [{"name": "user", "key": "user_id", "type": "int64"}], "source": "ml.fs.events", "timestamp": "event_ts",
                                          "features": [{"name": "clicks", "type": "int64"}], "online": False}),
        ("POST", f"{S}/features/{stats}/materialize", {}),
        ("POST", f"{S}/features/online", {"views": ["ml.fs.user_stats"], "entities": [{"user_id": 1}]}),
        ("POST", f"{S}/features/historical", {"entity_table": "ml.fs.labels", "timestamp": "seen_at", "views": ["ml.fs.user_stats"], "output": "ml.fs.stolen"}),
        ("GET", f"{S}/securables/{stats}/lineage", None),
        ("DELETE", f"{S}/securables/{stats}", None),
        ("POST", f"{S}/sql/statements", {"sql": "SELECT count(*) FROM ml.fs.training", "wait_s": 5}),
    ]
    for method, path, body in refused:
        code, _ = call(method, path, bob, body, ok=(200, 201, 202, 204, 400, 403, 404))
        if code != 404:
            fail(f"bob got {code}, not 404, from {method} {path}")
    if call("GET", f"{S}/features", bob)[1]["items"]:
        fail("bob's list of feature views is not empty")
    step(f"bob (a member with no grant) got 404 from all {len(refused)} routes and an empty list")

    call("DELETE", f"{S}/securables/{stats}", ana)
    for _ in range(120):
        time.sleep(0.5)
        if pg(ONLINE_DB, f"SELECT count(*) FROM loamz_features.online WHERE view_id = '{stats}'") == "0" and call("GET", f"{S}/features/{stats}", ana, ok=(200, 404))[0] == 404:
            break
    else:
        fail("the dropped view's values are still in the online store")
    left = pg(ONLINE_DB, "SELECT count(*) FROM loamz_features.online")
    step(f"dropping user_stats removed its online values (the {left} rows of shop_spend stay)")
    logs = open(f"{work}/server.log").read() + open(f"{work}/agent.log").read()
    if PG_PASS in logs.replace("loamz-dev-only", "") or TLS_PASS in logs:
        fail("the online store's password is in a log")
    step("the password of the online store is in neither the server's log nor the agent's")
    print("SMOKE PASS")


if __name__ == "__main__":
    try:
        main()
    finally:
        for p in procs:
            p.send_signal(signal.SIGTERM)
        for p in procs:
            try:
                p.wait(5)
            except subprocess.TimeoutExpired:
                p.kill()
        subprocess.run(["docker", "rm", "-f", TLS_NAME], capture_output=True)
        try:
            pg("data", f"DROP DATABASE IF EXISTS {ONLINE_DB} WITH (FORCE)")
        except Exception as e:  # noqa: BLE001
            print(f"cleanup: {e}", file=sys.stderr)
        if os.environ.get("KEEP_RUN"):
            print(f"run folder kept: {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)
