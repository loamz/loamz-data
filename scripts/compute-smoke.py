#!/usr/bin/env python3
"""A real query and a real job, end to end: a person's real Keycloak token, a table of a few rows, a compute agent running in gVisor.
Needs the dev stack (deploy/dev; RustFS included), `cargo build --release -p loamz-data-server -p loamz-runner`, ~/.cache/loamz/{runsc,rootfs}
(scripts/fetch-runsc.sh, server/runner/rootfs/build.sh). Uses only the standard library, and a throwaway folder.

  scripts/compute-smoke.py            (prints each step and what came back)

  REMOTE=ubuntu@host KEY=~/.ssh/key scripts/compute-smoke.py
      Runs the agent on that machine instead (as root, so gVisor holds each run to its memory and CPU limits). It connects out to
      this server through an ssh reverse tunnel. Needs ~/loamz-compute/{loamz-runner,runsc,rootfs} there (see CLAUDE.md).
"""
import json, os, signal, socket, subprocess, sys, tempfile, time, urllib.error, urllib.request

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")


def free_port() -> int:
    """A port nothing listens on now, so two runs (or a run and a leftover) never clash."""
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


API_PORT, FLIGHT_PORT, MLFLOW_PORT = free_port(), free_port(), free_port()
API = f"http://127.0.0.1:{API_PORT}"
# The binaries to run: release by default; `LOAMZ_BIN_DIR=target/debug` runs the ones the tests built, which saves a slow optimized build.
BIN_DIR = os.environ.get("LOAMZ_BIN_DIR", "target/release")
work = tempfile.mkdtemp(prefix="loamz-smoke-")
procs = []
# RustFS and OpenBao from deploy/dev/compose.yml (throwaway development values): the bucket key goes into the vault, as the server expects.
S3 = "http://127.0.0.1:9000"
BAO = "http://127.0.0.1:8200"
os.makedirs(work + "/bao", exist_ok=True)
open(work + "/bao/token", "w").write("loamz-dev-only")
urllib.request.urlopen(urllib.request.Request(BAO + "/v1/secret/data/loamz-data/bucket", data=json.dumps({"data": {"key_id": "loamz-dev", "secret": "loamz-dev-only"}}).encode(),
                                              headers={"X-Vault-Token": "loamz-dev-only"}, method="POST")).read()
SEED = ["uv", "run", "--quiet", "--script", os.path.join(ROOT, "scripts/iceberg_seed.py")]


def token(who):
    return subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), who], text=True).strip()


def call(method, path, tok, body=None, raw=None, ok=(200, 201, 202, 204)):
    data = raw if raw is not None else (json.dumps(body).encode() if body is not None else None)
    req = urllib.request.Request(API + path, data=data, method=method, headers={"Authorization": "Bearer " + tok, **({"Content-Type": "application/json"} if body is not None else {})})
    try:
        with urllib.request.urlopen(req, timeout=120) as r:
            raw_out = r.read()
            return r.status, (json.loads(raw_out) if raw_out and r.headers.get("Content-Type", "").startswith("application/json") else raw_out)
    except urllib.error.HTTPError as e:
        out = e.read()
        if e.code in ok:
            return e.code, out
        sys.exit(f"{method} {path} -> {e.code}: {out[:300]!r}")


def step(msg):
    print(f"  {msg}", flush=True)


def stop():
    for p in procs:
        p.send_signal(signal.SIGTERM)
    for p in procs:
        try:
            p.wait(5)
        except subprocess.TimeoutExpired:
            p.kill()


MLFLOW_PY = os.path.expanduser("~/.cache/loamz/mlflow-venv/bin/python")
if os.path.exists(MLFLOW_PY):
    # A stock MLflow server, reachable only on loopback: the Loamz server is its only client.
    procs.append(subprocess.Popen([MLFLOW_PY, "-m", "mlflow", "server", "--host", "127.0.0.1", "--port", str(MLFLOW_PORT), "--backend-store-uri", f"sqlite:///{work}/mlflow.db",
                                   "--static-prefix", "/mlflow-ui", "--workers", "1"], env={**os.environ, "MLFLOW_DISABLE_AGENT_HINT": "1"}, stdout=open(f"{work}/mlflow.log", "w"), stderr=subprocess.STDOUT))

try:
    env = {**os.environ, "LOAMZ_DATA_MLFLOW_URL": f"http://127.0.0.1:{MLFLOW_PORT}/mlflow-ui", "LOAMZ_DATA_LISTEN": f"127.0.0.1:{API_PORT}", "LOAMZ_DATA_DATABASE_URL": f"sqlite:{work}/d.db?mode=rwc",
           "LOAMZ_DATA_BUCKET": "loamz-data", "LOAMZ_DATA_BUCKET_ENDPOINT": S3, "LOAMZ_DATA_BUCKET_KEY_ID_REF": "loamz-data/bucket#key_id", "LOAMZ_DATA_BUCKET_SECRET_REF": "loamz-data/bucket#secret", "LOAMZ_DATA_BUCKET_STS_ENDPOINT": S3,
           "LOAMZ_DATA_FLIGHT_LISTEN": f"127.0.0.1:{FLIGHT_PORT}", "LOAMZ_DATA_RATE_LIMIT_PER_MINUTE": "100000", "LOAMZ_DATA_RATE_LIMIT_BURST": "5000", "LOAMZ_DATA_STORAGE_ALLOW_PRIVATE": "true", "LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV": "true", "LOAMZ_DATA_OPENBAO_ADDR": BAO, "LOAMZ_DATA_OPENBAO_TOKEN_FILE": work + "/bao/token", "LOAMZ_DATA_OIDC_ISSUER": "http://127.0.0.1:8082/realms/loamz"}
    procs.append(subprocess.Popen([os.path.join(ROOT, BIN_DIR, "loamz-data"), "serve"], env=env, stdout=open(f"{work}/server.log", "w"), stderr=subprocess.STDOUT))
    for _ in range(100):
        try:
            urllib.request.urlopen(API + "/readyz", timeout=1)
            break
        except Exception:  # noqa: BLE001
            time.sleep(0.1)
    ana = token("ana")
    _, me = call("GET", "/api/v1/me", ana)
    org = next(o["id"] for o in me["orgs"] if o["alias"] == "acme")
    call("POST", f"/api/v1/orgs/{org}/account", ana, {}, ok=(201, 409))
    _, w = call("POST", f"/api/v1/orgs/{org}/workspaces", ana, {"name": "Smoke"}, ok=(201, 409))
    ws = next(x["id"] for x in call("GET", f"/api/v1/orgs/{org}/workspaces", ana)[1]["items"] if x["name"] == "Smoke")
    S = f"/api/v1/workspaces/{ws}"
    WSID = ws
    mk = lambda kind, parent, name: call("POST", f"{S}/securables", ana, {"kind": kind, "parent_id": parent, "name": name})[1]["id"]
    cat = mk("catalog", "", "shop"); sch = mk("schema", cat, "main")
    out = mk("volume", sch, "results")
    seed = subprocess.run([*SEED, API + S + "/iceberg", "shop", "main.orders", "order_id BIGINT, region VARCHAR, amount BIGINT"],
                          input=json.dumps([[1, "north", 120], [2, "south", 80], [3, "north", 200], [4, "east", 50], [5, "south", 300]]), text=True, capture_output=True,
                          env={**os.environ, "LZ_TOKEN": ana})
    if seed.returncode:
        sys.exit("seeding failed: " + seed.stderr[-400:])
    orders = next(i["id"] for i in call("GET", f"{S}/securables?parent_id={sch}", ana)[1]["items"] if i["name"] == "orders")
    step("an Iceberg table of 5 rows was made and filled through the catalog, as any Iceberg client would (its files are in the RustFS bucket)")

    _, t = call("POST", f"{S}/compute/targets", ana, {"name": "this-machine", "max_memory_mb": 2048, "max_cpu_millis": 1000})
    secret = f"{work}/agent.secret"
    open(secret, "w").write(t["secret"]); os.chmod(secret, 0o600)
    remote, key = os.environ.get("REMOTE"), os.path.expanduser(os.environ.get("KEY", "~/.ssh/id_ed25519"))
    if remote:
        home = "/home/ubuntu/loamz-compute"
        subprocess.run(["ssh", "-i", key, "-o", "BatchMode=yes", remote, f"umask 077; cat > {home}/agent.secret"], input=t["secret"].encode(), check=True)
        agent_cmd = ["ssh", "-i", key, "-o", "BatchMode=yes", "-o", "ExitOnForwardFailure=yes", "-R", f"127.0.0.1:{API_PORT}:127.0.0.1:{API_PORT}", remote,
                     f"sudo env LOAMZ_DATA_URL=http://127.0.0.1:{API_PORT} LOAMZ_AGENT_SECRET_FILE={home}/agent.secret LOAMZ_RUNSC={home}/runsc "
                     f"LOAMZ_ROOTFS={home}/rootfs LOAMZ_WORK=/var/tmp/loamz-compute {home}/loamz-runner agent"]
        procs.append(subprocess.Popen(agent_cmd, stdout=open(f"{work}/agent.log", "w"), stderr=subprocess.STDOUT))
    else:
        cache = os.path.expanduser("~/.cache/loamz")
        aenv = {**os.environ, "LOAMZ_DATA_URL": API, "LOAMZ_AGENT_SECRET_FILE": secret, "LOAMZ_RUNSC": f"{cache}/runsc", "LOAMZ_ROOTFS": os.environ.get("LOAMZ_ROOTFS", f"{cache}/rootfs"),
                "LOAMZ_WORK": f"{work}/agent", "LOAMZ_PLATFORM": os.environ.get("LOAMZ_PLATFORM", "ptrace")}
        procs.append(subprocess.Popen([os.path.join(ROOT, BIN_DIR, "loamz-runner"), "agent"], env=aenv, stdout=open(f"{work}/agent.log", "w"), stderr=subprocess.STDOUT))
    for _ in range(150):
        time.sleep(0.2)
        if call("GET", f"{S}/compute/targets", ana)[1]["items"][0]["online"]:
            break
    step("the agent connected out and the compute shows as online")

    # Functions are tools that run as the caller on the same governed compute.
    definition = {"language": "sql", "description": "Add one", "parameters": [{"name": "x", "type": "integer", "required": True, "description": "number"}], "body": "SELECT :x + 1 AS answer", "reads": []}
    _, sql_fn = call("POST", f"{S}/securables", ana, {"kind": "function", "parent_id": sch, "name": "add_one", "definition": definition}, ok=(201,))
    definition = {"language": "python", "description": "Double", "parameters": [{"name": "x", "type": "integer", "required": True, "description": "number"}], "body": "import json\na = json.load(open('/workspace/args.json'))\nprint(json.dumps({'answer': a['x'] * 2}))", "reads": []}
    _, python_fn = call("POST", f"{S}/securables", ana, {"kind": "function", "parent_id": sch, "name": "double", "definition": definition}, ok=(201,))
    _, tools = call("GET", f"{S}/functions", ana)
    assert {"shop.main.add_one", "shop.main.double"}.issubset({t["name"] for t in tools["items"]}), tools
    _, sql_answer = call("POST", f"{S}/functions/{sql_fn['id']}/call", ana, {"arguments": {"x": 41}, "wait_s": 60}, ok=(200,))
    assert sql_answer["state"] == "succeeded" and sql_answer["result"]["rows"] == [[42]], sql_answer
    _, python_answer = call("POST", f"{S}/functions/{python_fn['id']}/call", ana, {"arguments": {"x": 21}, "wait_s": 60}, ok=(200,))
    assert python_answer["state"] == "succeeded" and python_answer["result"] == {"answer": 42}, python_answer
    step("listed and called SQL and Python functions as the caller")

    t0 = time.time()
    code, r = call("POST", f"{S}/sql/statements", ana, {"sql": "SELECT region, count(*) AS orders, sum(amount) AS total FROM shop.main.orders GROUP BY region ORDER BY total DESC", "wait_s": 60})
    step(f"the query came back {code} {r['state']} in {time.time() - t0:.1f} s (a cold sandbox, one process, one query)")
    if r["state"] != "succeeded":
        print("   ", json.dumps({k: r[k] for k in ("state", "error", "stderr", "stdout")}))
        print(open(f"{work}/agent.log").read()[-1500:])
        sys.exit(1)
    print("   columns:", [c["name"] for c in r["result"]["columns"]]); [print("   ", row) for row in r["result"]["rows"]]

    code, r2 = call("POST", f"{S}/sql/statements", ana, {"sql": "SELECT * FROM read_csv('/etc/passwd')", "wait_s": 5}, ok=(400,))
    step(f"a statement that reads a file is refused before it reaches compute ({code}): {json.loads(r2)['detail'][:70]}")
    _, r3 = call("POST", f"{S}/sql/statements", ana, {"sql": "SELECT nope FROM shop.main.orders", "wait_s": 60})
    step(f"a mistake in the SQL is an answer, not a crash: {r3['state']}: {r3['error'][:80]}")

    # A table input is the table's whole folder: its metadata names files by their address in the bucket, so a link makes that address
    # the folder, and PyIceberg reads the current snapshot from the copy.
    job = (
        "import json, os, socket, tempfile\nimport polars as pl, pyarrow.fs as pafs\nfrom pyiceberg.table import StaticTable\n"
        "t = StaticTable.from_metadata('/inputs/orders/' + json.load(open('/inputs/orders/loamz-table.json'))['metadata'])\n"
        "root = tempfile.mkdtemp(); link = os.path.join(root, t.metadata.location.split('://', 1)[1].strip('/'))\n"
        "os.makedirs(os.path.dirname(link)); os.symlink('/inputs/orders', link)\n"
        "t.io.fs_by_scheme = lambda scheme, netloc: pafs.SubTreeFileSystem(root, pafs.LocalFileSystem())\n"
        "df = pl.from_arrow(t.scan().to_arrow())\n"
        "open('/workspace/summary.json', 'w').write(json.dumps({'rows': df.height, 'total': int(df['amount'].sum())}))\nprint('rows', df.height)\n"
        "try:\n    socket.create_connection(('1.1.1.1', 53), timeout=2); print('NETWORK')\nexcept OSError: print('no network')\n"
    )
    _, j = call("POST", f"{S}/runs", ana, {"script": job, "inputs": [orders], "output": out, "timeout_s": 90})
    for _ in range(300):
        time.sleep(0.5)
        run = call("GET", f"{S}/runs/{j['id']}", ana)[1]
        if run["state"] not in ("queued", "running"):
            break
    step(f"the job ended {run['state']}; it printed {run['stdout'].split()}")
    files = call("GET", f"{S}/volumes/{out}/files", ana)[1]["items"]
    summary = call("GET", f"{S}/volumes/{out}/files/{files[0]['path']}", ana)[1]
    step(f"and its file reached the results volume through the API: {files[0]['path'].split('/')[-1]} = {summary.decode()}")
    # ---- shared code: a script imports from a folder of a volume (proposal 0010, python_path) ----
    code = mk("volume", sch, "code")
    call("PUT", f"{S}/volumes/{code}/files/common/clean.py", ana, raw=b"def tidy(text):\n    return ' '.join(text.split()).upper()\n")
    call("PUT", f"{S}/volumes/{code}/files/elsewhere/other.py", ana, raw=b"RAISE = 'not on the path'\n")
    shared = "from common.clean import tidy\nprint('imported:', tidy('  shared   code  works '))\ntry:\n    import elsewhere.other; print('LEAK')\nexcept ImportError: print('only the named folder')\n"
    _, sj = call("POST", f"{S}/runs", ana, {"script": shared, "python_path": [{"volume": code, "path": ""}], "output": out, "timeout_s": 60})
    for _ in range(300):
        time.sleep(0.5)
        sr = call("GET", f"{S}/runs/{sj['id']}", ana)[1]
        if sr["state"] not in ("queued", "running"):
            break
    assert sr["state"] == "succeeded" and "imported: SHARED CODE WORKS" in sr["stdout"], sr
    # A folder narrower than the volume's root puts only that folder on the path: `common` is then not a package of the path.
    _, nj = call("POST", f"{S}/runs", ana, {"script": "import clean\nprint('imported:', clean.tidy(' a  b '))", "python_path": [{"volume": code, "path": "common"}], "output": out, "timeout_s": 60})
    for _ in range(300):
        time.sleep(0.5)
        nr = call("GET", f"{S}/runs/{nj['id']}", ana)[1]
        if nr["state"] not in ("queued", "running"):
            break
    assert nr["state"] == "succeeded" and "imported: A B" in nr["stdout"], nr
    step(f"a script imported shared code from a volume ({sr['stdout'].strip().splitlines()[0]}), only the folders named were on its path, and a folder of the volume alone worked too")
    # ---- the write path (proposal 0005): a file is imported as a table through the two doors ----
    def wait_run(run_id, seconds=150):
        for _ in range(seconds * 2):
            time.sleep(0.5)
            r = call("GET", f"{S}/runs/{run_id}", ana)[1]
            if r["state"] not in ("queued", "running"):
                return r
        sys.exit("the run did not end")

    call("PUT", f"{S}/volumes/{out}/files/people.csv", ana, raw=b"id,name,age\n1,Ana,31\n2,Bo,45\n3,Cy,27\n")
    _, imp = call("POST", f"{S}/imports", ana, {"target": "shop.main.people", "volume": out, "path": "people.csv"})
    done = wait_run(imp["id"])
    if done["state"] != "succeeded":
        print(json.dumps({k: done[k] for k in ("state", "error", "stderr", "stdout")}))
        print(open(f"{work}/agent.log").read()[-2000:])
        sys.exit("the import failed")
    people = next(i["id"] for i in call("GET", f"{S}/securables?parent_id={sch}", ana)[1]["items"] if i["name"] == "people")
    step(f"a CSV in a volume was imported as shop.main.people through the doors: {done['stdout'].strip()}")
    _, cnt = call("POST", f"{S}/sql/statements", ana, {"sql": "SELECT count(*) AS n, sum(age) AS ages FROM shop.main.people", "wait_s": 60})
    step(f"and a statement reads it back: {cnt['result']['rows']}")
    assert cnt["result"]["rows"] == [[3, "103"]], cnt
    call("PUT", f"{S}/volumes/{out}/files/more.csv", ana, raw=b"id,name,age\n4,Di,52\n")
    _, imp2 = call("POST", f"{S}/imports", ana, {"target": "shop.main.people", "volume": out, "path": "more.csv", "mode": "append"})
    appended = wait_run(imp2["id"])
    if appended["state"] != "succeeded":
        sys.exit("the append failed: " + json.dumps({k: appended[k] for k in ("state", "error", "stderr", "stdout")})[:1500])
    _, cnt2 = call("POST", f"{S}/sql/statements", ana, {"sql": "SELECT count(*) FROM shop.main.people", "wait_s": 60})
    step(f"an append added a row: {cnt2['result']['rows']}")
    assert cnt2["result"]["rows"] == [[4]], cnt2

    _, compact_run = call(
        "POST",
        f"{S}/tables/{people}/maintenance",
        ana,
        {"action": "compact"},
    )
    compacted = wait_run(compact_run["id"])
    if compacted["state"] != "succeeded":
        sys.exit("compaction failed: " + json.dumps({k: compacted[k] for k in ("state", "error", "stderr")})[:6000])
    step(f"compaction rewrote the table without changing its rows: {compacted['stdout'].strip()}")

    time.sleep(2)
    call("PUT", f"{S}/volumes/{out}/files/last.csv", ana, raw=b"id,name,age\n5,Eli,38\n")
    _, imp3 = call("POST", f"{S}/imports", ana, {"target": "shop.main.people", "volume": out, "path": "last.csv", "mode": "append"})
    appended_again = wait_run(imp3["id"])
    if appended_again["state"] != "succeeded":
        sys.exit("the second append failed: " + json.dumps({k: appended_again[k] for k in ("state", "error", "stderr")})[:1500])
    _, expire_run = call(
        "POST",
        f"{S}/tables/{people}/maintenance",
        ana,
        {"action": "expire", "older_than": 1},
    )
    expired = wait_run(expire_run["id"])
    if expired["state"] != "succeeded":
        sys.exit("snapshot expiry failed: " + json.dumps({k: expired[k] for k in ("state", "error", "stderr")})[:6000])
    _, after_expiry = call("POST", f"{S}/sql/statements", ana, {"sql": "SELECT count(*) FROM shop.main.people", "wait_s": 60})
    assert after_expiry["result"]["rows"] == [[5]], after_expiry
    step(f"expiry kept the live snapshot readable: {expired['stdout'].strip()} rows={after_expiry['result']['rows'][0][0]}")

    # Replace swaps the rows; an address on the machine's own network is refused before anything is fetched.
    call("PUT", f"{S}/volumes/{out}/files/fresh.csv", ana, raw=b"id,name,age\n9,Zed,60\n8,Yan,20\n")
    _, imp3 = call("POST", f"{S}/imports", ana, {"target": "shop.main.people", "volume": out, "path": "fresh.csv", "mode": "replace"})
    replaced = wait_run(imp3["id"])
    if replaced["state"] != "succeeded":
        sys.exit("the replace failed: " + json.dumps({k: replaced[k] for k in ("state", "error", "stderr", "stdout")})[:1500])
    _, cnt3 = call("POST", f"{S}/sql/statements", ana, {"sql": "SELECT count(*), sum(age) FROM shop.main.people", "wait_s": 60})
    step(f"a replace swapped the rows: {cnt3['result']['rows']}")
    assert cnt3["result"]["rows"] == [[2, "80"]], cnt3
    _, bad = call("POST", f"{S}/imports", ana, {"target": "shop.main.fetched", "url": "https://127.0.0.1/x.csv"})
    refused = wait_run(bad["id"])
    step(f"an address on the machine's own network was refused: {refused['state']}, {refused['error'] or refused['stderr']!r}"[:200])
    assert refused["state"] == "failed" and "x.csv" not in json.dumps(refused), refused
    _, http = call("POST", f"{S}/imports", ana, {"target": "shop.main.fetched", "url": "http://example.com/x.csv"}, ok=(400,))

    # A whole result as Arrow: the machine puts the file beside the data (in the bucket), and the server only signs a short-lived address.
    many = ", ".join(f"shop.main.orders t{i}" for i in range(6))
    t1 = time.time()
    _, big = call("POST", f"{S}/sql/statements", ana, {"sql": f"SELECT t0.order_id, t0.region, t0.amount FROM {many}", "export": True, "wait_s": 90})
    if big["state"] != "succeeded":
        print(open(f"{work}/agent.log").read()[-1500:])
        sys.exit("the exported statement failed: " + json.dumps({k: big[k] for k in ("state", "error", "stderr")})[:800])
    kept = big["result"]["export"]
    _, link = call("GET", f"{S}/runs/{big['id']}/result", ana)
    assert link["format"] == "application/vnd.apache.arrow.stream" and link["bytes"] == kept["bytes"], link
    # Read straight from the bucket with the signed address alone: no credential of ours is sent.
    import pyarrow.ipc as ipc
    with urllib.request.urlopen(link["url"], timeout=60) as r:
        table = ipc.open_stream(r).read_all()
    assert table.num_rows == kept["rows"] == 5 ** 6 and table.column_names == ["order_id", "region", "amount"], (table.num_rows, kept)
    step(f"a whole result ({table.num_rows} rows, {kept['bytes']} bytes) was kept beside the data and read as an Arrow stream straight from the bucket in {time.time() - t1:.1f} s")
    code, _ = call("GET", f"{S}/runs/{big['id']}/result", "not-a-token", ok=(401,))
    step(f"and the address is only given to someone with a token ({code})")

    # A whole result saved as Parquet in the person's volume, by the machine, with a key that makes sending it again harmless.
    home = mk("volume", sch, "agent_files")
    body = {"sql": f"SELECT t0.order_id, t0.region, t0.amount FROM {many}", "save": {"volume": home, "thread": "t1"}, "idempotency_key": "turn-1", "wait_s": 90}
    t2 = time.time()
    _, saved = call("POST", f"{S}/sql/statements", ana, body)
    if saved["state"] != "succeeded":
        print(open(f"{work}/agent.log").read()[-1500:])
        sys.exit("saving the result failed: " + json.dumps({k: saved[k] for k in ("state", "error", "stderr")})[:800])
    kept = saved["result"]["export"]
    assert kept["format"] == "parquet" and kept["volume"] == home and kept["path"] == f"threads/t1/results/{saved['id']}.parquet" and kept["rows"] == 5 ** 6, kept
    assert len(saved["result"]["rows"]) == 20, "the preview"
    _, again = call("POST", f"{S}/sql/statements", ana, body)
    assert again["id"] == saved["id"], "the same key is the same run"
    import io, pyarrow.parquet as pq
    _, raw = call("GET", f"{S}/volumes/{home}/files/{kept['path']}", ana)
    table = pq.read_table(io.BytesIO(raw))
    assert table.num_rows == 5 ** 6 and table.schema.names == ["order_id", "region", "amount"], table.schema
    step(f"a whole result ({kept['rows']} rows, {kept['bytes']} bytes) was saved as Parquet in the person's volume at {kept['path']} in {time.time() - t2:.1f} s; sending it again returned the same run")

    # Code in the sandbox reads the saved result in place, through the machine's storage broker: nothing is downloaded before it starts.
    reader = (
        "import json, urllib.request, urllib.error, os\nimport loamz, polars as pl\n"
        f"p = loamz.path('agent_files', '{kept['path']}')\n"
        "n = pl.scan_parquet(p).select(pl.len()).collect().item()\n"
        "few = pl.scan_parquet(p).filter(pl.col('order_id') < 3).select(pl.len()).collect().item()\n"
        "local = loamz.fetch('agent_files', '" + kept['path'] + "')\n"
        "# the sandbox may only read: a write and another volume's folder are refused, and no real key is in reach\n"
        "req = urllib.request.Request('http://' + loamz.endpoint() + '/loamz-data/' + p.split('/', 3)[3] + '.x', data=b'x', method='PUT')\n"
        "try:\n    urllib.request.urlopen(req); put = 200\nexcept urllib.error.HTTPError as e:\n    put = e.code\n"
        "try:\n    urllib.request.urlopen('http://' + loamz.endpoint() + '/loamz-data/elsewhere/x'); other = 200\nexcept urllib.error.HTTPError as e:\n    other = e.code\n"
        "print(json.dumps({'rows': n, 'filtered': few, 'fetched_bytes': os.path.getsize(local), 'put': put, 'other': other, 'keys': [v for k, v in os.environ.items() if 'loamz-dev' in v]}))\n"
    )
    for attempt in (1, 2):
        _, rj = call("POST", f"{S}/runs", ana, {"script": reader, "reads": [home], "output": out, "timeout_s": 120})
        rr = wait_run(rj["id"])
        if rr["state"] != "succeeded":
            print(open(f"{work}/agent.log").read()[-1500:])
            sys.exit("the job that reads the volume in place failed: " + rr["error"] + " | " + rr["stderr"][-900:])
        seen = json.loads(rr["stdout"].strip().splitlines()[-1])
        assert seen["rows"] == 5 ** 6 and seen["filtered"] == 2 * 5 ** 5 and seen["put"] == 403 and seen["other"] == 403 and seen["keys"] == [], seen
        step(f"a job read the saved result in place through the broker (Polars and a one-file fetch), run {attempt}: {seen['rows']} rows, a write is refused ({seen['put']}), another folder is refused ({seen['other']}), no key in its environment")
    served = [l for l in open(f"{work}/agent.log").read().splitlines() if "storage broker for a job" in l]
    step("broker traffic per run: " + " | ".join(l.split("served_bytes")[1].split(" storage")[0].strip()[:60] for l in served[-2:]))

    # A job commits what it leaves in /workspace/out to the person's volume, under this run's own path, each file create-only. A link
    # in the folder and a name that is not plain are refused and reported, and a run that did not commit everything is failed.
    writer = ("import loamz, os, polars as pl\n"
              "pl.DataFrame({'x': [1, 2, 3]}).write_csv(loamz.out('summary.csv'))\n"
              "open(loamz.out('charts/one.txt'), 'w').write('chart')\n")
    _, c1 = call("POST", f"{S}/runs", ana, {"script": writer, "commit": {"volume": home, "thread": "t1"}, "timeout_s": 120})
    done1 = wait_run(c1["id"])
    if done1["state"] != "succeeded":
        print(open(f"{work}/agent.log").read()[-1500:])
        sys.exit("the commit job failed: " + done1["error"] + " | " + done1["stderr"][-600:])
    got1 = json.loads(done1["result"]) if isinstance(done1["result"], str) else done1["result"]
    paths = sorted(f["path"] for f in got1["committed"])
    assert paths == [f"threads/t1/runs/{c1['id']}/charts/one.txt", f"threads/t1/runs/{c1['id']}/summary.csv"] and not got1["failed"], got1
    _, back = call("GET", f"{S}/volumes/{home}/files/{paths[1]}", ana)
    assert back.decode().split() == ["x", "1", "2", "3"], back
    step(f"a job committed its outputs to the thread: {[p.split('/', 4)[-1] for p in paths]}; the file read back through the API")
    sneaky = ("import loamz, os\nopen(loamz.out('ok.txt'), 'w').write('fine')\n"
              "os.symlink('/etc/passwd', '/workspace/out/leak')\nopen('/workspace/out/bad;name', 'w').write('x')\n")
    _, c2 = call("POST", f"{S}/runs", ana, {"script": sneaky, "commit": {"volume": home, "thread": "t1"}, "timeout_s": 120})
    done2 = wait_run(c2["id"])
    got2 = json.loads(done2["result"]) if isinstance(done2["result"], str) else done2["result"]
    names = sorted(f["path"].rsplit("/", 1)[-1] for f in got2["committed"])
    assert done2["state"] == "failed" and names == ["ok.txt"] and len(got2["failed"]) == 2, (done2["state"], got2)
    _, listing = call("GET", f"{S}/volumes/{home}/files", ana)
    assert not any(f"{c2['id']}/leak" in f["path"] or "bad" in f["path"] for f in listing["items"]), "a refused file must not be in the volume"
    step(f"a link and an odd name were refused and reported, the good file stayed, and the run failed: {done2['error'][:110]}")
    _, closed = call("DELETE", f"{S}/volumes/{home}/threads/t1", ana)
    _, left = call("GET", f"{S}/volumes/{home}/files", ana)
    assert not any(f["path"].startswith("threads/t1/") for f in left["items"]), left
    code, _ = call("POST", f"{S}/runs", ana, {"script": writer, "commit": {"volume": home, "thread": "t1"}, "timeout_s": 60}, ok=(409,))
    step(f"deleting the thread removed its files, and new work on it is refused for now ({code})")

    # The BI connection: an Arrow Flight SQL client (ADBC, as a BI tool's driver would be) signs in with the workspace id and a token,
    # runs a statement, lists what it may see, and is refused with a wrong token. The rows are the same as the HTTP API's.
    flight = subprocess.run(
        [os.path.expanduser("~/.cache/loamz/spike-venv/bin/python"), "-c", (
            "import sys, json\nimport adbc_driver_flightsql.dbapi as fl\n"
            "ws, tok, good = sys.argv[1:4]\n"
            "con = fl.connect('grpc://127.0.0.1:%FLIGHT%', db_kwargs={'username': ws, 'password': tok})\n"
            "cur = con.cursor()\n"
            "cur.execute('SELECT region, count(*) AS n, sum(amount) AS total FROM shop.main.orders GROUP BY region ORDER BY region')\n"
            "t = cur.fetch_arrow_table()\n"
            "objs = con.adbc_get_objects(depth='tables').read_all().to_pylist()\n"
            "names = sorted(f\"{c['catalog_name']}.{s['db_schema_name']}.{x['table_name']}\" for c in objs for s in (c['catalog_db_schemas'] or []) for x in (s['db_schema_tables'] or []))\n"
            "bad = None\n"
            "try:\n    fl.connect('grpc://127.0.0.1:%FLIGHT%', db_kwargs={'username': ws, 'password': 'not-a-token'})\n    c2 = fl.connect('grpc://127.0.0.1:%FLIGHT%', db_kwargs={'username': ws, 'password': 'not-a-token'}); c2.cursor().execute('SELECT 1')\nexcept Exception as e:\n    bad = type(e).__name__\n"
            "print(json.dumps({'rows': t.to_pylist(), 'types': [str(f.type) for f in t.schema], 'tables': names, 'bad': bad}, default=str))\n").replace("%FLIGHT%", str(FLIGHT_PORT)),
         WSID, ana, "x"], capture_output=True, text=True)
    if flight.returncode:
        sys.exit("the BI connection failed: " + flight.stderr[-800:])
    seen = json.loads(flight.stdout.strip().splitlines()[-1])
    assert [r["region"] for r in seen["rows"]] == ["east", "north", "south"] and [r["n"] for r in seen["rows"]] == [1, 2, 2], seen
    assert "shop.main.orders" in seen["tables"] and "shop.main.people" in seen["tables"], seen["tables"]
    assert seen["bad"], "a wrong token must be refused"
    step(f"a BI client (ADBC over Arrow Flight SQL) signed in, ran a statement ({len(seen['rows'])} groups, types {seen['types']}), listed {len(seen['tables'])} tables it may see, and a wrong token was refused ({seen['bad']})")

    # The standard MLflow client, pointed at the workspace's tracking address with a Loamz token: an experiment is a catalog object, a run
    # is logged and found again, and a person who was given nothing sees none of it.
    if os.path.exists(MLFLOW_PY):
        for _ in range(60):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{MLFLOW_PORT}/version", timeout=1)
                break
            except OSError:
                time.sleep(1)
        client = (
            "import json, os, mlflow\nfrom mlflow import MlflowClient\n"
            "mlflow.set_experiment('shop.main.churn')\n"
            "with mlflow.start_run(run_name='r1') as run:\n    mlflow.log_param('depth', 4)\n    mlflow.log_metric('auc', 0.91, step=1)\n    mlflow.set_tag('who', 'ana')\n    rid = run.info.run_id\n"
            "c = MlflowClient()\n"
            "got = c.get_run(rid)\n"
            "found = mlflow.search_runs(experiment_names=['shop.main.churn'])\n"
            "exps = [e.name for e in c.search_experiments()]\n"
            "hist = [m.value for m in c.get_metric_history(rid, 'auc')]\n"
            "print(json.dumps({'param': got.data.params, 'metric': got.data.metrics, 'runs': len(found), 'experiments': exps, 'history': hist, 'user': got.info.user_id}))\n")
        mlflow_env = {**os.environ, "MLFLOW_DISABLE_AGENT_HINT": "1", "MLFLOW_TRACKING_URI": f"{API}/api/v1/workspaces/{WSID}/mlflow", "MLFLOW_TRACKING_TOKEN": ana}
        done = subprocess.run([MLFLOW_PY, "-c", client], env=mlflow_env, capture_output=True, text=True)
        if done.returncode:
            print(open(f"{work}/server.log").read()[-800:])
            sys.exit("the MLflow client failed: " + done.stderr[-1200:])
        got = json.loads(done.stdout.strip().splitlines()[-1])
        assert got["param"] == {"depth": "4"} and got["metric"] == {"auc": 0.91} and got["runs"] == 1 and got["experiments"] == ["shop.main.churn"] and got["history"] == [0.91], got
        _, listing = call("GET", f"{S}/securables?parent_id={sch}", ana)
        assert any(i["kind"] == "experiment" and i["name"] == "churn" for i in listing["items"]), listing
        step(f"the stock MLflow client logged a run through the gateway and read it back ({got['param']}, {got['metric']}); the experiment shop.main.churn is a catalog object; user_id is {got['user']}")
        # Files of a run: the stock client uploads, lists and downloads them through the gateway, which keeps them in the catalog's own
        # storage; a path with a trick in it is refused.
        files = (
            "import json, os, tempfile, mlflow\nfrom mlflow import MlflowClient\n"
            "mlflow.set_experiment('shop.main.churn')\n"
            "c = MlflowClient()\n"
            "with mlflow.start_run(run_name='files') as run:\n"
            "    mlflow.log_text('hello', 'notes/a.txt')\n"
            "    mlflow.log_dict({'k': [1, 2]}, 'conf.json')\n"
            "    p = os.path.join(tempfile.mkdtemp(), 'big.bin'); open(p, 'wb').write(os.urandom(3 * 1024 * 1024))\n"
            "    mlflow.log_artifact(p, 'blobs')\n"
            "    rid = run.info.run_id\n"
            "top = sorted((a.path, a.is_dir) for a in c.list_artifacts(rid))\n"
            "inner = sorted((a.path, a.file_size) for a in c.list_artifacts(rid, 'blobs'))\n"
            "text = open(c.download_artifacts(rid, 'notes/a.txt')).read()\n"
            "conf = json.load(open(c.download_artifacts(rid, 'conf.json')))\n"
            "size = os.path.getsize(c.download_artifacts(rid, 'blobs/big.bin'))\n"
            "try:\n    mlflow.log_text('x', '../escape.txt'); refused = False\n"
            "except Exception as e:\n    refused = True\n"
            "print(json.dumps({'top': top, 'inner': inner, 'text': text, 'conf': conf, 'size': size, 'refused': refused}))\n")
        done = subprocess.run([MLFLOW_PY, "-c", files], env=mlflow_env, capture_output=True, text=True)
        if done.returncode:
            print(open(f"{work}/server.log").read()[-800:])
            sys.exit("the MLflow client could not use run files: " + done.stderr[-1500:])
        got = json.loads([l for l in done.stdout.splitlines() if l.startswith("{")][-1])
        assert got["top"] == [["blobs", True], ["conf.json", False], ["notes", True]] and got["inner"] == [["blobs/big.bin", 3 * 1024 * 1024]] and got["text"] == "hello" and got["conf"] == {"k": [1, 2]} and got["size"] == 3 * 1024 * 1024 and got["refused"], got
        step("the stock MLflow client uploaded files of a run (text, JSON, a 3 MiB file), listed and downloaded them through the gateway, and a path with .. was refused")
        # Traces: the stock client's @mlflow.trace goes through the gateway; the trace is the maker's, and its spans come back without what they
        # saw (content is off unless the experiment turns it on).
        traced = (
            "import json, mlflow\nfrom mlflow import MlflowClient\n"
            "mlflow.set_experiment('shop.main.churn')\n"
            "@mlflow.trace\ndef answer(question):\n    return {'answer': 42}\n"
            "answer('what is six times seven?')\n"
            "mlflow.flush_trace_async_logging()\n"
            "c = MlflowClient()\n"
            "exp = mlflow.get_experiment_by_name('shop.main.churn').experiment_id\n"
            "found = c.search_traces(experiment_ids=[exp])\n"
            "span = found[0].data.spans[0] if found else None\n"
            "print(json.dumps({'n': len(found), 'name': span.name if span else None, 'inputs': str(span.inputs) if span else None, 'outputs': str(span.outputs) if span else None}))\n")
        done = subprocess.run([MLFLOW_PY, "-c", traced], env=mlflow_env, capture_output=True, text=True)
        if done.returncode:
            print(open(f"{work}/server.log").read()[-800:])
            sys.exit("the MLflow client could not trace through the gateway: " + done.stderr[-1500:])
        got = json.loads([l for l in done.stdout.splitlines() if l.startswith("{")][-1])
        assert got["n"] >= 1 and got["name"] == "answer" and "six times seven" not in (got["inputs"] or "") and "content not kept" in (got["inputs"] or ""), got
        step(f"the stock MLflow client traced a function through the gateway: {got['n']} trace(s), span '{got['name']}', its input kept as '{got['inputs'][:40]}...'")
        # The same through OpenTelemetry: any OTLP exporter can send spans to the gateway; they get the same cleaning and the same owner.
        otel = (
            "import json, os, time, mlflow\nfrom mlflow import MlflowClient\n"
            "from opentelemetry.sdk.trace import TracerProvider\n"
            "from opentelemetry.sdk.trace.export import SimpleSpanProcessor\n"
            "from opentelemetry.exporter.otlp.proto.http.trace_exporter import OTLPSpanExporter\n"
            "exp = MlflowClient().get_experiment_by_name('shop.main.churn').experiment_id\n"
            "ex = OTLPSpanExporter(endpoint=os.environ['MLFLOW_TRACKING_URI'] + '/v1/traces', headers={'Authorization': 'Bearer ' + os.environ['MLFLOW_TRACKING_TOKEN'], 'x-mlflow-experiment-id': exp})\n"
            "tp = TracerProvider(); tp.add_span_processor(SimpleSpanProcessor(ex))\n"
            "with tp.get_tracer('smoke').start_as_current_span('otel-answer') as sp:\n"
            "    sp.set_attribute('mlflow.spanInputs', json.dumps('what is six times seven?'))\n"
            "    sp.set_attribute('model', 'm1')\n"
            "tp.shutdown()\n"
            "found = []\n"
            "for _ in range(20):\n"
            "    found = [t for t in MlflowClient().search_traces(experiment_ids=[exp]) if any(s.name == 'otel-answer' for s in t.data.spans)]\n"
            "    if found: break\n"
            "    time.sleep(0.5)\n"
            "span = [s for s in found[0].data.spans if s.name == 'otel-answer'][0] if found else None\n"
            "print(json.dumps({'n': len(found), 'inputs': str(span.inputs) if span else None}))\n")
        done = subprocess.run([MLFLOW_PY, "-c", otel], env=mlflow_env, capture_output=True, text=True)
        if done.returncode:
            print(open(f"{work}/server.log").read()[-800:])
            sys.exit("an OTLP exporter could not send spans through the gateway: " + done.stderr[-1500:])
        got = json.loads([l for l in done.stdout.splitlines() if l.startswith("{")][-1])
        assert got["n"] == 1 and "six times seven" not in (got["inputs"] or ""), got
        step("a standard OpenTelemetry exporter sent a span to the gateway; it came back with its input not kept")
        # An evaluation: the stock client's mlflow.genai.evaluate with code scorers (no outside judge) runs a function over a small dataset;
        # each row is a trace with its scores attached as assessments, and the run keeps the metrics.
        evaluate = (
            "import json, mlflow\nfrom mlflow import MlflowClient\nfrom mlflow.genai.scorers import scorer\n"
            "mlflow.set_experiment('shop.main.churn')\n"
            "@scorer\ndef exact(outputs, expectations):\n    return outputs == expectations['expected_response']\n"
            "@scorer\ndef short(outputs) -> bool:\n    return len(outputs) < 50\n"
            "def predict(question):\n    return '42' if 'six' in question else 'no'\n"
            "data = [{'inputs': {'question': 'six times seven?'}, 'expectations': {'expected_response': '42'}},\n"
            "        {'inputs': {'question': 'other?'}, 'expectations': {'expected_response': 'yes'}}]\n"
            "r = mlflow.genai.evaluate(data=data, predict_fn=predict, scorers=[exact, short])\n"
            "mlflow.flush_trace_async_logging()\n"
            "run = MlflowClient().get_run(r.run_id)\n"
            "traces = mlflow.search_traces(run_id=r.run_id, return_type='list')\n"
            "names = sorted({a.name for t in traces for a in t.info.assessments})\n"
            "inputs = sorted({str(s.inputs) for t in traces for s in t.data.spans})\n"
            "print(json.dumps({'metrics': {k: float(v) for k, v in r.metrics.items()}, 'run_metrics': dict(run.data.metrics), 'traces': len(traces), 'assessments': names, 'inputs': inputs}))\n")
        done = subprocess.run([MLFLOW_PY, "-c", evaluate], env=mlflow_env, capture_output=True, text=True)
        if done.returncode:
            print(open(f"{work}/server.log").read()[-1500:])
            sys.exit("mlflow.genai.evaluate failed through the gateway: " + done.stderr[-2500:])
        got = json.loads([l for l in done.stdout.splitlines() if l.startswith("{")][-1])
        assert got["metrics"] == {"exact/mean": 0.5, "short/mean": 1.0} and got["run_metrics"].get("exact/mean") == 0.5 and got["traces"] == 2 and {"exact", "short"} <= set(got["assessments"]), got
        assert not any("six times seven" in i for i in got["inputs"]), got
        step(f"mlflow.genai.evaluate ran two code scorers over two rows through the gateway: {got['metrics']}, {got['traces']} traces with scores attached, row content not kept")
        # Prompts are registered models with a tag: here they are catalog objects, versioned and aliased, found by search, and gone from
        # MLflow when the catalog drops them.
        prompts = (
            "import json, mlflow\nfrom mlflow import genai\n"
            "genai.register_prompt(name='shop.main.greeting', template='Hello {{name}}', commit_message='first')\n"
            "genai.register_prompt(name='shop.main.greeting', template='Hi {{name}}!', commit_message='second')\n"
            "genai.set_prompt_alias('shop.main.greeting', alias='prod', version=2)\n"
            "a = genai.load_prompt('prompts:/shop.main.greeting/1').template\n"
            "b = genai.load_prompt('prompts:/shop.main.greeting@prod').template\n"
            "found = [p.name for p in genai.search_prompts()]\n"
            "print(json.dumps({'v1': a, 'prod': b, 'found': found}))\n")
        done = subprocess.run([MLFLOW_PY, "-c", prompts], env=mlflow_env, capture_output=True, text=True)
        if done.returncode:
            print(open(f"{work}/server.log").read()[-800:])
            sys.exit("the MLflow prompts failed: " + done.stderr[-1200:])
        seen = json.loads(done.stdout.strip().splitlines()[-1])
        assert seen == {"v1": "Hello {{name}}", "prod": "Hi {{name}}!", "found": ["shop.main.greeting"]}, seen
        _, listing = call("GET", f"{S}/securables?parent_id={sch}", ana)
        prompt = next(i for i in listing["items"] if i["name"] == "greeting")
        assert prompt["kind"] == "prompt", prompt
        step(f"prompts through the gateway: two versions, an alias, loaded by version and by alias, found by search; shop.main.greeting is a catalog {prompt['kind']}")
        call("DELETE", f"{S}/securables/{prompt['id']}", ana)
        for _ in range(40):
            time.sleep(0.5)
            _, listing = call("GET", f"{S}/securables?parent_id={sch}", ana)
            if not any(i["name"] == "greeting" for i in listing["items"]):
                break
        gone = subprocess.run([MLFLOW_PY, "-c", "import mlflow\nfrom mlflow import genai\ntry:\n    genai.load_prompt('prompts:/shop.main.greeting/1'); print('STILL THERE')\nexcept Exception as e:\n    print('gone', type(e).__name__)\n"],
                              env=mlflow_env, capture_output=True, text=True)
        direct = urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{MLFLOW_PORT}/api/2.0/mlflow/registered-models/search?max_results=100")).read().decode()
        assert "gone" in gone.stdout and "greeting" not in direct, (gone.stdout, direct[:300])
        step("dropping the prompt in the catalog removed it from MLflow itself: the client cannot load it and MLflow's own list does not hold it")

        # Someone who is not in the workspace gets nothing, with a token that is valid.
        other = subprocess.run([MLFLOW_PY, "-c", "import mlflow\ntry:\n    print(mlflow.get_experiment_by_name('shop.main.churn'))\nexcept Exception as e:\n    print('refused', type(e).__name__)\n"],
                               env={**mlflow_env, "MLFLOW_TRACKING_TOKEN": token("bob")}, capture_output=True, text=True)
        assert "None" in other.stdout or "refused" in other.stdout, other.stdout + other.stderr[-300:]
        step(f"a person outside the workspace sees nothing of it: {other.stdout.strip().splitlines()[-1]}")

    # A catalog on a customer's storage location: its bytes are read and written with the location's own credential, in its own
    # bucket (here on the same RustFS). The installation's own bucket is refused: it is reached without a location.
    import pyarrow.fs as pafs
    bucket = pafs.S3FileSystem(endpoint_override="127.0.0.1:9000", scheme="http", access_key="loamz-dev", secret_key="loamz-dev-only", region="us-east-1", allow_bucket_creation=True)
    bucket.create_dir("loamz-customer")
    _, cred = call("POST", f"{S}/storage/credentials", ana, {"name": "rustfs", "provider": "rustfs", "endpoint": S3,
                                                              "secret": {"kind": "sts", "access_key_id": "loamz-dev", "secret_access_key": "loamz-dev-only"}})
    folder = f"smoke-{int(time.time())}"
    refused, _ = call("POST", f"{S}/storage/locations", ana, {"name": "own", "credential_id": cred["id"], "bucket": "loamz-data", "prefix": folder}, ok=(400, 201))
    assert refused == 400, "the installation's own bucket was registered as a location"
    _, loc = call("POST", f"{S}/storage/locations", ana, {"name": "cust", "credential_id": cred["id"], "bucket": "loamz-customer", "prefix": folder})
    ccat = call("POST", f"{S}/securables", ana, {"kind": "catalog", "name": "cust", "location": "cust"})[1]["id"]
    csch = mk("schema", ccat, "main")
    cvol = mk("volume", csch, "inbox")
    call("PUT", f"{S}/volumes/{cvol}/files/p.csv", ana, raw=b"id,name\n1,Ana\n2,Bo\n3,Cy\n4,Di\n")
    _, imp4 = call("POST", f"{S}/imports", ana, {"target": "cust.main.people", "volume": cvol, "path": "p.csv"})
    onloc = wait_run(imp4["id"])
    if onloc["state"] != "succeeded":
        print(open(f"{work}/agent.log").read()[-1500:])
        sys.exit("the import into a table on a customer location failed: " + json.dumps({k: onloc[k] for k in ("state", "error", "stderr", "stdout")})[:1500])
    _, cnt4 = call("POST", f"{S}/sql/statements", ana, {"sql": "SELECT count(*) FROM cust.main.people", "wait_s": 60})
    assert cnt4["state"] == "succeeded" and cnt4["result"]["rows"] == [[4]], cnt4
    step(f"a table on the customer's location was written through its credential and read back: {cnt4['result']['rows']}")
    found = [f for f in bucket.get_file_info(pafs.FileSelector(f"loamz-customer/{folder}", recursive=True)) if f.type == pafs.FileType.File]
    assert found, f"nothing under {folder}/"
    step(f"and its files are under the location's own folder {folder}/ in the bucket: {len(found)} files")

    # The doors refuse what the run did not declare, from inside the sandbox.
    probe = (
        "import sys, json, urllib.request, urllib.error\nsys.path.insert(0, '/inputs/job')\nimport loamz_doors\n"
        f"cat, s3 = loamz_doors.start('{ws}')\nseen = {{}}\n"
        "def code(url, method='GET', data=None):\n"
        "    try:\n        return urllib.request.urlopen(urllib.request.Request(url, data=data, method=method), timeout=20).status\n"
        "    except urllib.error.HTTPError as e:\n        return e.code\n    except Exception as e:\n        return type(e).__name__\n"
        f"seen['securables'] = code(f'http://127.0.0.1:{{cat.split(\":\")[2].split(\"/\")[0]}}/api/v1/workspaces/{ws}/securables')\n"
        "seen['other bucket'] = code(f'http://{s3}/other-bucket/x')\n"
        "seen['elsewhere in the bucket'] = code(f'http://{s3}/loamz-data/nowhere/x')\n"
        "seen['delete'] = code(f'http://{s3}/loamz-data/nowhere/x', 'DELETE')\n"
        "print(json.dumps(seen))\n"
    )
    _, j3 = call("POST", f"{S}/runs", ana, {"script": probe, "table_writes": ["shop.main.people"], "timeout_s": 60})
    r3 = wait_run(j3["id"])
    seen = json.loads(r3["stdout"].strip().splitlines()[-1]) if r3["state"] == "succeeded" else None
    step(f"inside a write lease, the doors answer: {seen}")
    assert seen and all(v == 403 for v in seen.values()), (r3["state"], r3["error"], r3["stderr"][-400:], seen)

    if remote:
        # As root, gVisor holds a run to its limits. 1 CPU of two, and 2 GB of the machine's twelve.
        busy = "import os, time\nt0=time.time()\nkids=[]\nfor _ in range(2):\n    p=os.fork()\n    if p==0:\n        end=t0+5\n        while time.time()<end: pass\n        os._exit(0)\n    kids.append(p)\n[os.waitpid(k,0) for k in kids]\nwall=time.time()-t0\nc=os.times()\nprint('cpus worth', round((c.children_user+c.children_system)/wall,2), 'of', os.cpu_count(), 'visible')\n"
        eat = "b=bytearray(1536*1024*1024); b[::4096]=b'x'*len(b[::4096]); print('1.5 GB ok', flush=True)\nc=bytearray(2560*1024*1024); c[::4096]=b'x'*len(c[::4096]); print('2.5 GB ok (should not get here)')\n"
        for name, script in (("cpu", busy), ("memory", eat)):
            _, j2 = call("POST", f"{S}/runs", ana, {"script": script, "inputs": [], "output": out, "memory_mb": 2048, "cpu_millis": 1000, "timeout_s": 120})
            for _ in range(600):
                time.sleep(0.5)
                run2 = call("GET", f"{S}/runs/{j2['id']}", ana)[1]
                if run2["state"] not in ("queued", "running"):
                    break
            step(f"{name} limit job: {run2['state']}; printed {run2['stdout'].split()}; {run2['error']}")
    print("smoke ok")
finally:
    try:
        # Takes the smoke catalog away, and with it every file it left in the bucket.
        call("DELETE", f"{S}/securables/{cat}", ana)
        time.sleep(4)
    except NameError:
        pass
    stop()
    if os.environ.get("REMOTE"):
        subprocess.run(["ssh", "-i", os.path.expanduser(os.environ.get("KEY", "~/.ssh/id_ed25519")), "-o", "BatchMode=yes", os.environ["REMOTE"], "rm -f /home/ubuntu/loamz-compute/agent.secret; sudo pkill -f '[l]oamz-compute/loamz-runner agent'; true"], check=False)
    log = open(f"{work}/agent.log").read() if os.path.exists(f"{work}/agent.log") else ""
    if "--keep" not in sys.argv and "ok" in log + "ok":
        pass
