#!/usr/bin/env python3
"""End-to-end ingestion proof against the dev Postgres container (127.0.0.1:55434) and an isolated server.

Creates a throwaway database + table in 127.0.0.1:55434, starts a fresh loamz-data server + loamz-runner
agent on free ports (without touching port 8020), creates a connection, tests it (SELECT 1 + version),
ingests via dlt through the runner's egress door into nyc.main.<table_name>, reads it back with SQL,
and verifies an unauthorized caller (bob) gets 404 on both the connection and the target table.
"""
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
BIN_DIR = os.environ.get("LOAMZ_BIN_DIR", "target/debug")
S3 = "http://127.0.0.1:9000"
BAO = "http://127.0.0.1:8200"
PG_HOST = "127.0.0.1"
PG_PORT = 55434
PG_USER = "data"
PG_PASS = "data-dev-only"
THROW_DB = f"ingest_smoke_{os.getpid()}"


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def token(who: str) -> str:
    env = os.environ.copy()
    if not env.get("LOAMZ_DEV_ACCOUNTS"):
        local = os.path.join(ROOT, ".dev/accounts.json")
        if os.path.exists(local):
            env["LOAMZ_DEV_ACCOUNTS"] = local
        else:
            common = subprocess.check_output(
                ["git", "-C", ROOT, "rev-parse", "--git-common-dir"], text=True
            ).strip()
            env["LOAMZ_DEV_ACCOUNTS"] = os.path.abspath(os.path.join(ROOT, common, "..", ".dev/accounts.json"))
    return subprocess.check_output(
        [sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), who],
        text=True,
        env=env,
    ).strip()


def call(api: str, method: str, path: str, tok: str, body=None, ok=(200, 201, 202, 204)):
    data = json.dumps(body).encode() if body is not None else None
    headers = {"Authorization": f"Bearer {tok}"}
    if body is not None:
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(api + path, data=data, method=method, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=120) as r:
            raw = r.read()
            parsed = json.loads(raw) if raw and r.headers.get("Content-Type", "").startswith("application/json") else raw
            return r.status, parsed
    except urllib.error.HTTPError as e:
        out = e.read()
        if e.code in ok:
            return e.code, out
        raise RuntimeError(f"{method} {path} -> {e.code}: {out[:400]!r}")


def pg_exec(db: str, sql: str) -> None:
    cmd = [
        "docker", "compose", "-f", os.path.join(ROOT, "deploy/dev/compose.yml"),
        "exec", "-T", "postgres", "psql", "-U", PG_USER, "-d", db, "-c", sql,
    ]
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL)


def main() -> None:
    work = tempfile.mkdtemp(prefix="loamz-ingest-smoke-")
    procs = []
    api_port = free_port()
    flight_port = free_port()
    api = f"http://127.0.0.1:{api_port}"

    try:
        print(f"1. Creating throwaway Postgres database {THROW_DB} on {PG_HOST}:{PG_PORT}...")
        pg_exec("data", f"CREATE DATABASE {THROW_DB};")
        pg_exec(
            THROW_DB,
            "CREATE TABLE public.orders (id INT PRIMARY KEY, customer TEXT, amount DOUBLE PRECISION);"
            "INSERT INTO public.orders VALUES (1, 'Alice', 12.5), (2, 'Bob', 20.0), (3, 'Carol', 7.5);",
        )

        os.makedirs(f"{work}/bao", exist_ok=True)
        with open(f"{work}/bao/token", "w") as f:
            f.write("loamz-dev-only")
        urllib.request.urlopen(
            urllib.request.Request(
                f"{BAO}/v1/secret/data/loamz-data/bucket",
                data=json.dumps({"data": {"key_id": "loamz-dev", "secret": "loamz-dev-only"}}).encode(),
                headers={"X-Vault-Token": "loamz-dev-only"},
                method="POST",
            )
        ).read()

        print(f"2. Starting isolated loamz-data server on port {api_port}...")
        env = {
            **os.environ,
            "LOAMZ_DATA_LISTEN": f"127.0.0.1:{api_port}",
            "LOAMZ_DATA_DATABASE_URL": f"sqlite:{work}/d.db?mode=rwc",
            "LOAMZ_DATA_BUCKET": "loamz-data",
            "LOAMZ_DATA_BUCKET_ENDPOINT": S3,
            "LOAMZ_DATA_BUCKET_KEY_ID_REF": "loamz-data/bucket#key_id",
            "LOAMZ_DATA_BUCKET_SECRET_REF": "loamz-data/bucket#secret",
            "LOAMZ_DATA_BUCKET_STS_ENDPOINT": S3,
            "LOAMZ_DATA_FLIGHT_LISTEN": f"127.0.0.1:{flight_port}",
            "LOAMZ_DATA_RATE_LIMIT_PER_MINUTE": "100000",
            "LOAMZ_DATA_RATE_LIMIT_BURST": "5000",
            "LOAMZ_DATA_STORAGE_ALLOW_PRIVATE": "true",
            "LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV": "true",
            "LOAMZ_DATA_OPENBAO_ADDR": BAO,
            "LOAMZ_DATA_OPENBAO_TOKEN_FILE": f"{work}/bao/token",
            "LOAMZ_DATA_OIDC_ISSUER": "http://127.0.0.1:8082/realms/loamz",
        }
        procs.append(
            subprocess.Popen(
                [os.path.join(ROOT, BIN_DIR, "loamz-data"), "serve"],
                env=env,
                stdout=open(f"{work}/server.log", "w"),
                stderr=subprocess.STDOUT,
            )
        )
        for _ in range(100):
            try:
                urllib.request.urlopen(f"{api}/readyz", timeout=1)
                break
            except Exception:
                time.sleep(0.1)
        else:
            raise RuntimeError("isolated server did not become ready")

        ana = token("ana")
        bob = token("bob")
        _, me = call(api, "GET", "/api/v1/me", ana)
        ws = me["workspaces"][0]["id"]

        _, cat = call(api, "POST", f"/api/v1/workspaces/{ws}/securables", ana, {"kind": "catalog", "parent_id": "", "name": "nyc"})
        _, sch = call(api, "POST", f"/api/v1/workspaces/{ws}/securables", ana, {"kind": "schema", "parent_id": cat["id"], "name": "main"})

        _, tgt = call(api, "POST", f"/api/v1/workspaces/{ws}/compute/targets", ana, {"name": "smoke-runner", "max_memory_mb": 2048, "max_cpu_millis": 1000})
        secret_file = f"{work}/agent.secret"
        with open(secret_file, "w") as sf:
            sf.write(tgt["secret"])
        os.chmod(secret_file, 0o600)
        os.makedirs(f"{work}/runner", exist_ok=True)
        runner_env = {
            **os.environ,
            "LOAMZ_DATA_URL": api,
            "LOAMZ_AGENT_SECRET_FILE": secret_file,
            "LOAMZ_RUNSC": os.path.expanduser("~/.cache/loamz/runsc"),
            "LOAMZ_ROOTFS": os.path.expanduser(os.environ.get("LOAMZ_ROOTFS", "~/.cache/loamz/rootfs")),
            "LOAMZ_WORK": f"{work}/runner",
            "LOAMZ_PLATFORM": os.environ.get("LOAMZ_PLATFORM", "ptrace"),
            "LOAMZ_ROOTLESS": "1",
        }
        if not runner_env.get("LOAMZ_WORKER_BIN"):
            common = subprocess.check_output(
                ["git", "-C", ROOT, "rev-parse", "--git-common-dir"], text=True
            ).strip()
            main_root = os.path.abspath(os.path.join(ROOT, common, ".."))
            for d in [os.path.join(ROOT, BIN_DIR), os.path.join(main_root, "target/debug"), os.path.join(main_root, "target/release")]:
                w = os.path.join(d, "loamz-worker")
                if os.path.exists(w) and os.path.exists(os.path.join(d, "libduckdb.so")):
                    runner_env["LOAMZ_WORKER_BIN"] = w
                    break
        procs.append(
            subprocess.Popen(
                [os.path.join(ROOT, BIN_DIR, "loamz-runner"), "agent"],
                env=runner_env,
                stdout=open(f"{work}/runner.log", "w"),
                stderr=subprocess.STDOUT,
            )
        )
        for _ in range(150):
            time.sleep(0.2)
            if call(api, "GET", f"/api/v1/workspaces/{ws}/compute/targets", ana)[1]["items"][0]["online"]:
                break
        else:
            raise RuntimeError("runner did not come online")

        print("3. Creating and testing connection pg_smoke through egress door...")
        call(
            api, "POST", f"/api/v1/workspaces/{ws}/connections", ana,
            {
                "name": "pg_smoke",
                "kind": "postgres",
                "host": PG_HOST,
                "port": PG_PORT,
                "database": THROW_DB,
                "username": PG_USER,
                "password": PG_PASS,
                "tls_mode": "disable",
                "allowed_hosts": [PG_HOST],
            },
        )
        _, test_res = call(api, "POST", f"/api/v1/workspaces/{ws}/connections/pg_smoke/test?wait_s=30", ana, {})
        assert test_res["ok"] is True, f"test failed: {test_res}"
        assert "public.orders" in test_res.get("tables", []), f"missing public.orders: {test_res}"
        print(f"   Connected! version={test_res.get('version')!r}, tables={test_res.get('tables')}")

        print("4. Ingesting public.orders via dlt -> Iceberg nyc.main.smoke_orders...")
        _, run = call(
            api, "POST", f"/api/v1/workspaces/{ws}/ingest", ana,
            {
                "connection": "pg_smoke",
                "source": {"tables": ["public.orders"]},
                "target": "nyc.main.smoke_orders",
                "mode": "create",
            },
        )
        run_id = run["id"]
        for _ in range(90):
            _, cur = call(api, "GET", f"/api/v1/workspaces/{ws}/runs/{run_id}", ana)
            if cur["state"] in ("succeeded", "failed", "cancelled", "timed_out"):
                break
            time.sleep(1.0)
        assert cur["state"] == "succeeded", f"ingest run failed: {cur}"
        print(f"   Ingest succeeded! stdout={cur['stdout'].strip()}")

        print("5. Reading nyc.main.smoke_orders back with SQL...")
        _, sql_run = call(
            api, "POST", f"/api/v1/workspaces/{ws}/sql/statements", ana,
            {"sql": "SELECT count(*) AS n, sum(amount) AS total FROM nyc.main.smoke_orders", "wait_s": 30},
        )
        assert sql_run["state"] == "succeeded", f"sql failed: {sql_run}"
        rows = sql_run["result"]["rows"]
        assert rows == [[3, 40.0]], f"unexpected SQL rows: {rows}"
        print(f"   SQL read-back verified: rows={rows}")

        print("5b. Ingesting again: append doubles the rows, merge on id puts back one row per id, replace swaps them...")
        for mode, expected in (("append", [[6, 80.0]]), ("merge", [[3, 40.0]]), ("replace", [[3, 40.0]])):
            body = {"connection": "pg_smoke", "source": {"tables": ["public.orders"]}, "target": "nyc.main.smoke_orders", "mode": mode}
            if mode == "merge":
                body["key"] = "id"
            _, run = call(api, "POST", f"/api/v1/workspaces/{ws}/ingest", ana, body)
            for _ in range(90):
                _, cur = call(api, "GET", f"/api/v1/workspaces/{ws}/runs/{run['id']}", ana)
                if cur["state"] in ("succeeded", "failed", "cancelled", "timed_out"):
                    break
                time.sleep(1.0)
            assert cur["state"] == "succeeded", f"{mode} ingest failed: {cur}"
            _, sql_run = call(
                api, "POST", f"/api/v1/workspaces/{ws}/sql/statements", ana,
                {"sql": "SELECT count(*) AS n, sum(amount) AS total FROM nyc.main.smoke_orders", "wait_s": 30},
            )
            assert sql_run["state"] == "succeeded" and sql_run["result"]["rows"] == expected, f"{mode}: {sql_run}"
            print(f"   {mode}: {sql_run['result']['rows']}")

        print("6. Verifying bob (without grant) gets 404 on connection and target...")
        st_conn, _ = call(api, "GET", f"/api/v1/workspaces/{ws}/connections/pg_smoke", bob, ok=(404,))
        assert st_conn == 404, f"expected 404 for bob on connection, got {st_conn}"
        st_sql, _ = call(
            api, "POST", f"/api/v1/workspaces/{ws}/sql/statements", bob,
            {"sql": "SELECT count(*) FROM nyc.main.smoke_orders", "wait_s": 5},
            ok=(404,),
        )
        assert st_sql == 404, f"expected 404 for bob on target, got {st_sql}"
        print("   bob got 404 on connection and target!")
        print("SMOKE PASS")
    finally:
        for p in procs:
            p.send_signal(signal.SIGTERM)
        for p in procs:
            try:
                p.wait(5)
            except subprocess.TimeoutExpired:
                p.kill()
        try:
            pg_exec("data", f"DROP DATABASE IF EXISTS {THROW_DB} WITH (FORCE);")
        except Exception as e:
            print(f"cleanup warning: {e}", file=sys.stderr)
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
