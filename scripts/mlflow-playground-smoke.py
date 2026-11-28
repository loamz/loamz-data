#!/usr/bin/env python3
"""MLflow's own Playground, through our gateway door, end to end (proposal 0015): its own server (a fresh database, free ports), its own MLflow with
its roles and AI gateway, a tiny OpenAI-compatible provider (https on loopback, in this script only), and the real MLflow page driven by Playwright
(web/e2e/mlflow-playground.mjs) as ana (a workspace admin) and bob (a member with no access to the endpoint).

It proves: a message typed in MLflow's Playground returns the provider's answer and is counted under ana (the call list and the usage); bob sees no
endpoint in MLflow's lists and gets 404 when he invokes it; once ana's budget is used up, the next call from the page is refused; MLflow's own gateway
admin (secrets, endpoints, budgets) is not reachable through the page's door.

  scripts/mlflow-playground-smoke.py        takes the machine lock itself (do not wrap it in scripts/heavy.sh)
                                            LOAMZ_BIN_DIR=<folder with loamz-data>  (default: $CARGO_TARGET_DIR/debug; built first)
                                            KEEP_RUN=1 keeps the run folder   HOLD=<seconds> leaves the stack up and prints its addresses
                                            SHOTS=<folder> keeps a screenshot of the page after each step

Needs the dev containers up (docker compose -f deploy/dev/compose.yml up -d), `python3 deploy/dev/seed.py` run once, MLflow with `mlflow[auth]` in
~/.cache/loamz/mlflow-venv, and `web/node_modules` (pnpm install) with a Playwright browser. It uses the dev OpenBao under a path of its own and
the dev RustFS bucket; the dev stack's ports are not touched. Standard library only."""
import hashlib, http.client, http.server, json, os, shutil, signal, socket, ssl, subprocess, sys, tempfile, threading, time, urllib.error, urllib.request

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
if not os.environ.get("HEAVY_INSIDE"):
    os.environ["HEAVY_INSIDE"] = "1"
    os.execv(f"{ROOT}/scripts/heavy.sh", [f"{ROOT}/scripts/heavy.sh", sys.executable, os.path.abspath(__file__), *sys.argv[1:]])

CACHE = os.path.expanduser("~/.cache/loamz")
TARGET = os.environ.get("CARGO_TARGET_DIR", f"{ROOT}/target")
BIN = os.environ.get("LOAMZ_BIN_DIR", f"{TARGET}/debug")
MLFLOW_PY = f"{CACHE}/mlflow-venv/bin/python"
BAO, S3 = "http://127.0.0.1:8200", "http://127.0.0.1:9000"
run_id = hashlib.sha256(os.urandom(8)).hexdigest()[:8]
work = tempfile.mkdtemp(prefix="loamz-playground-smoke-")
procs: list[subprocess.Popen] = []
mlflow_pid = 0


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


API_PORT, FLIGHT_PORT, MLFLOW_PORT, PROVIDER_PORT = free_port(), free_port(), free_port(), free_port()
API = f"http://127.0.0.1:{API_PORT}"


def step(msg):
    print(f"  {msg}", flush=True)


def fail(msg):
    print(f"FAIL: {msg}", flush=True)
    for name in ("server.log", "mlflow/mlflow.log"):
        path = os.path.join(work, name)
        if os.path.exists(path):
            print(f"--- tail of {name}", flush=True)
            print(open(path, errors="replace").read()[-1500:], flush=True)
    stop()
    os._exit(1)


def check(condition, msg):
    if not condition:
        fail(msg)


def stop():
    for p in procs:
        try:
            p.send_signal(signal.SIGTERM)
        except OSError:
            pass
    if mlflow_pid:
        try:
            os.killpg(mlflow_pid, signal.SIGTERM)
        except OSError:
            pass
    for p in procs:
        try:
            p.wait(5)
        except subprocess.TimeoutExpired:
            p.kill()
    try:
        bao("DELETE", f"/v1/secret/metadata/loamz-data/playground-smoke-{run_id}")
    except Exception:  # noqa: BLE001
        pass
    if os.environ.get("KEEP_RUN") == "1":
        print(f"run folder kept: {work}")
    else:
        shutil.rmtree(work, ignore_errors=True)


def bao(method, path, body=None):
    req = urllib.request.Request(BAO + path, data=json.dumps(body).encode() if body is not None else None, method=method, headers={"X-Vault-Token": "loamz-dev-only"})
    with urllib.request.urlopen(req, timeout=5) as r:
        return r.read()


# ---- the model provider: OpenAI-compatible, https on loopback, test only ---------------------------------------------------------------------------------
provider_calls: list[dict] = []


class Provider(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
        provider_calls.append(body)
        said = next((m["content"] for m in reversed(body.get("messages", [])) if m.get("role") == "user"), "")
        answer = f"provider answer #{len(provider_calls)} to: {said}"
        out = {"id": "x", "object": "chat.completion", "created": 1, "model": body.get("model", ""),
               "choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": answer}}],
               "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}}
        data = json.dumps(out).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


# ---- calls ------------------------------------------------------------------------------------------------------------------------------------------------------
def token(who):
    env = {**os.environ, "LOAMZ_DEV_ACCOUNTS": os.environ.get("LOAMZ_DEV_ACCOUNTS") or next(
        p for p in (f"{ROOT}/.dev/accounts.json", os.path.join(ROOT, "..", "loamz-data", ".dev", "accounts.json")) if os.path.exists(p))}
    return subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), who], text=True, env=env).strip()


def call(method, path, tok, body=None, ok=(200, 201, 202, 204)):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(API + path, data=data, method=method, headers={"Authorization": "Bearer " + tok, **({"Content-Type": "application/json"} if body is not None else {})})
    try:
        with urllib.request.urlopen(req, timeout=60) as r:
            out = r.read()
            return r.status, (json.loads(out) if out and r.headers.get("Content-Type", "").startswith("application/json") else out)
    except urllib.error.HTTPError as e:
        out = e.read()
        if e.code in ok:
            return e.code, out
        fail(f"{method} {path} -> {e.code}: {out[:300]!r}")


def wait_http(url, seconds, what):
    for _ in range(seconds * 5):
        try:
            urllib.request.urlopen(url, timeout=1)
            return
        except urllib.error.HTTPError:
            return
        except Exception:  # noqa: BLE001
            time.sleep(0.2)
    fail(f"{what} did not answer at {url}")


class Page:
    """What a browser holds for the framed MLflow page: its cookie on `m-<ws>.localhost`, and calls made with it exactly as the page makes them."""

    def __init__(self, ws, tok):
        self.host = f"m-{ws}.localhost:{API_PORT}"
        self.ws, self.tok = ws, tok
        conn = http.client.HTTPConnection("127.0.0.1", API_PORT, timeout=30)
        conn.request("GET", f"/mlflow-ui/exchange?ticket={self.ticket()}&quiet=1", headers={"Host": self.host})
        reply = conn.getresponse()
        reply.read()
        check(reply.status == 204, f"the ticket was not redeemed: {reply.status}")
        self.cookie = reply.getheader("Set-Cookie").split(";")[0]

    def ticket(self):
        """A new one-time ticket (the console's frame redeems one per page, and so does a browser here)."""
        return call("POST", f"/api/v1/workspaces/{self.ws}/mlflow-ui/session", self.tok, {})[1]["ticket"]

    def call(self, method, path, body=None):
        conn = http.client.HTTPConnection("127.0.0.1", API_PORT, timeout=60)
        headers = {"Host": self.host, "Cookie": self.cookie, **({"Content-Type": "application/json"} if body is not None else {})}
        conn.request(method, "/mlflow-ui/" + path, body=json.dumps(body) if body is not None else None, headers=headers)
        reply = conn.getresponse()
        raw = reply.read()
        try:
            return reply.status, json.loads(raw)
        except ValueError:
            return reply.status, raw


def browser(page, experiment, prompt="", pick="", shot=""):
    """Runs web/e2e/mlflow-playground.mjs (Playwright): a person opens MLflow's Playground (and sends `prompt` to the endpoint `pick`); what it saw, as JSON."""
    env = {**os.environ, "ORIGIN": f"http://{page.host}", "WS": page.ws, "TICKET": page.ticket(), "EXPERIMENT": experiment, "PROMPT": prompt, "PICK": pick,
           "OUT": os.environ.get("SHOTS", "")}
    out = subprocess.run(["node", f"{ROOT}/web/e2e/mlflow-playground.mjs"], cwd=f"{ROOT}/web", capture_output=True, text=True, timeout=180, env=env)
    if out.returncode != 0:
        fail(f"the browser step failed:\n{out.stdout[-1500:]}\n{out.stderr[-1500:]}")
    return json.loads(out.stdout.strip().splitlines()[-1])


def main():
    global mlflow_pid
    watchdog = threading.Timer(420, lambda: (print("FAIL: gave up after 7 minutes", flush=True), os._exit(2)))
    watchdog.daemon = True
    watchdog.start()
    check(os.path.exists(MLFLOW_PY), f"missing {MLFLOW_PY} (see the top of this script)")
    check(os.path.isdir(f"{ROOT}/web/node_modules/playwright"), "web/node_modules has no playwright: cd web && pnpm install")
    # This tree's program (a build is incremental), copied at once: worktrees share one target folder, and a build in another would replace it.
    subprocess.run(["cargo", "build", "-p", "loamz-data-server"], cwd=ROOT, check=True)
    binary = f"{work}/loamz-data"
    shutil.copy(f"{BIN}/loamz-data", binary)
    check(b"ajax-api/3.0/mlflow/gateway/endpoints/list" in open(binary, "rb").read(), f"{BIN}/loamz-data was built from another tree (a shared target folder): build this one, then run again")
    for name in ("bao", "mlflow"):
        os.makedirs(f"{work}/{name}", exist_ok=True)
    open(f"{work}/bao/token", "w").write("loamz-dev-only")
    try:
        bao("POST", "/v1/secret/data/loamz-data/bucket", {"data": {"key_id": "loamz-dev", "secret": "loamz-dev-only"}})
    except Exception as e:  # noqa: BLE001
        fail(f"OpenBao is not running (docker compose -f deploy/dev/compose.yml up -d): {e}")

    # The provider, over https with a certificate that only this run's MLflow is told to trust.
    cert, key = f"{work}/provider-cert.pem", f"{work}/provider-key.pem"
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", "/CN=localhost", "-addext", "subjectAltName=DNS:localhost,IP:127.0.0.1",
                    "-keyout", key, "-out", cert], check=True, capture_output=True)
    provider = http.server.ThreadingHTTPServer(("127.0.0.1", PROVIDER_PORT), Provider)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, key)
    provider.socket = context.wrap_socket(provider.socket, server_side=True)
    threading.Thread(target=provider.serve_forever, daemon=True).start()

    # MLflow as Loamz runs it (its own roles, workspaces, AI gateway and artifacts folder); its keys go to a vault path of this run's own.
    menv = {**os.environ, "SSL_CERT_FILE": cert, "REQUESTS_CA_BUNDLE": cert, "MLFLOW_GATEWAY_API_BASE_ALLOW_PRIVATE_IPS": "true"}
    started = subprocess.run(["bash", "-c", 'source scripts/lib-mlflow.sh; mlflow_native "$1" "$2" "$3"; echo $MLFLOW_PID', "_", f"{work}/mlflow", str(MLFLOW_PORT), MLFLOW_PY],
                             cwd=ROOT, env=menv, capture_output=True, text=True, check=True)
    mlflow_pid = int(started.stdout.strip().splitlines()[-1])
    secret_path = f"loamz-data/playground-smoke-{run_id}/mlflow"
    bao("POST", f"/v1/secret/data/{secret_path}", {"data": {"door_key": open(f"{work}/mlflow/door.key").read(), "kek": open(f"{work}/mlflow/kek").read()}})
    wait_http(f"http://127.0.0.1:{MLFLOW_PORT}/mlflow-ui/health", 60, "MLflow")
    step(f"MLflow (its own roles, workspaces and AI gateway) is up on {MLFLOW_PORT}; the model provider answers on https://localhost:{PROVIDER_PORT}")

    env = {**os.environ, "LOAMZ_DATA_LISTEN": f"127.0.0.1:{API_PORT}", "LOAMZ_DATA_FLIGHT_LISTEN": f"127.0.0.1:{FLIGHT_PORT}", "LOAMZ_DATA_DATABASE_URL": f"sqlite:{work}/data.db?mode=rwc",
           "LOAMZ_DATA_MLFLOW_URL": f"http://127.0.0.1:{MLFLOW_PORT}/mlflow-ui", "LOAMZ_DATA_MLFLOW_DOOR_KEY_REF": f"{secret_path}#door_key", "LOAMZ_DATA_GATEWAY_KEK_REF": f"{secret_path}#kek",
           "LOAMZ_DATA_GATEWAY_SYNC_SECONDS": "2", "LOAMZ_DATA_BUCKET": "loamz-data", "LOAMZ_DATA_BUCKET_ENDPOINT": S3, "LOAMZ_DATA_BUCKET_STS_ENDPOINT": S3,
           "LOAMZ_DATA_BUCKET_KEY_ID_REF": "loamz-data/bucket#key_id", "LOAMZ_DATA_BUCKET_SECRET_REF": "loamz-data/bucket#secret", "LOAMZ_DATA_OPENBAO_ADDR": BAO,
           "LOAMZ_DATA_OPENBAO_TOKEN_FILE": f"{work}/bao/token", "LOAMZ_DATA_DIRECTORY_SECRET_REF": "loamz-data/directory#secret", "LOAMZ_DATA_OIDC_ISSUER": "http://127.0.0.1:8082/realms/loamz",
           "LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV": "true", "LOAMZ_DATA_STORAGE_ALLOW_PRIVATE": "true", "LOAMZ_DATA_RATE_LIMIT_PER_MINUTE": "100000", "LOAMZ_DATA_RATE_LIMIT_BURST": "5000"}
    procs.append(subprocess.Popen([binary, "serve"], env=env, stdout=open(f"{work}/server.log", "w"), stderr=subprocess.STDOUT))
    wait_http(API + "/readyz", 60, "the server")

    ana, bob = token("ana"), token("bob")
    _, me = call("GET", "/api/v1/me", ana)
    org = next(o["id"] for o in me["orgs"] if o["alias"] == "acme")
    call("POST", f"/api/v1/orgs/{org}/account", ana, {}, ok=(201, 409))
    call("POST", f"/api/v1/orgs/{org}/workspaces", ana, {"name": "Playground"}, ok=(201, 409))
    ws = next(x["id"] for x in call("GET", f"/api/v1/orgs/{org}/workspaces", ana)[1]["items"] if x["name"] == "Playground")
    S = f"/api/v1/workspaces/{ws}"
    G = f"{S}/gateway"
    bob_id = "user:" + call("GET", "/api/v1/me", bob)[1]["subject"]
    call("PUT", f"{S}/members", ana, {"principal": bob_id, "role": "user"})

    # MLflow learns of a workspace when it is first used (any tracking call does it); managing the gateway before that is refused by MLflow.
    call("POST", f"{S}/mlflow/api/2.0/mlflow/experiments/search", ana, {"max_results": 1})
    call("POST", f"{G}/secrets", ana, {"name": "provider", "provider": "openai", "api_key": "sk-smoke-0123456789", "api_base": f"https://localhost:{PROVIDER_PORT}/v1"})
    call("POST", f"{G}/endpoints", ana, {"name": "assistant", "kind": "chat", "models": [{"provider": "openai", "model": "gpt-4o-mini", "secret": "provider"}]})
    mk = lambda kind, parent, name: call("POST", f"{S}/securables", ana, {"kind": kind, "parent_id": parent, "name": name})[1]["id"]
    schema = mk("schema", mk("catalog", "", "lab"), "main")
    _, made = call("POST", f"{S}/mlflow/api/2.0/mlflow/experiments/create", ana, {"name": "lab.main.playground_smoke"})
    experiment = made["experiment_id"]
    step(f"workspace Playground: provider key, the chat endpoint 'assistant' (gpt-4o-mini) and the experiment {experiment}; bob is a member with no access to it")

    if os.environ.get("HOLD"):
        print(f"HOLD api={API} ws={ws} experiment={experiment} provider=https://localhost:{PROVIDER_PORT}", flush=True)
        time.sleep(int(os.environ["HOLD"]))
        return

    pa, pb = Page(ws, ana), Page(ws, bob)
    list_path = "ajax-api/3.0/mlflow/gateway/endpoints/list"
    chat_path = "gateway/mlflow/v1/chat/completions"
    hello = {"model": "assistant", "messages": [{"role": "user", "content": "hello"}]}

    # 1. Through the door, as the page calls it: ana lists the endpoint and calls it; bob sees nothing and gets 404.
    st, listed = pa.call("GET", list_path)
    check(st == 200 and [e["name"] for e in listed["endpoints"]] == ["assistant"], f"ana's list: {st} {listed}")
    leaked = [w for w in ("secret", "created_by", "sk-smoke") if w in json.dumps(listed)]
    check(not leaked, f"the list shows what is not hers: {leaked}")
    st, listed = pb.call("GET", list_path)
    check(st == 200 and listed["endpoints"] == [], f"bob's list: {st} {listed}")
    st, _ = pb.call("POST", chat_path, hello)
    check(st == 404 and not provider_calls, f"bob's call: {st}, the provider was asked {len(provider_calls)} times")
    step("through the door: ana's endpoint list has 'assistant' (no key name, no maker), bob's is empty and his call is 404 (the provider was not asked)")

    # 2. MLflow's gateway administration is not reachable from the page, not even by an admin of the workspace.
    for method, path, body in (("GET", "ajax-api/3.0/mlflow/gateway/secrets/list", None), ("POST", "ajax-api/3.0/mlflow/gateway/secrets/create", {"secret_name": "x", "provider": "openai", "secret_value": {"api_key": "x"}}),
                               ("POST", "ajax-api/3.0/mlflow/gateway/endpoints/create", {"name": "x"}), ("GET", "ajax-api/3.0/mlflow/gateway/budgets/list", None),
                               ("GET", "ajax-api/3.0/mlflow/gateway/provider-config?provider=openai", None), ("POST", "gateway/assistant/mlflow/invocations", {"input": ["a"]})):
        st, _ = pa.call(method, path, body)
        check(st == 404, f"{method} {path} as ana should be 404, got {st}")
    check(len(call("GET", f"{G}/endpoints", ana)[1]["items"]) == 1 and len(call("GET", f"{G}/secrets", ana)[1]["items"]) == 1, "nothing was created through the page")
    step("through the door: MLflow's secrets, endpoint, budget, provider and invocation calls are 404 for ana, an admin; nothing was created")

    # 3. The real page as ana: a message from MLflow's Playground returns the provider's answer.
    seen = browser(pa, experiment, prompt="What is Loamz Data?", pick="assistant")
    step(f"MLflow's Playground as ana: endpoint picker offered {seen['options']}; sidebar Playground link visible: {seen['links']['playground']}, AI Gateway link visible: {seen['links']['gateway']}")
    check(seen["options"] == ["assistant"], f"ana's picker: {seen['options']}")
    check(seen["links"] == {"playground": True, "gateway": False}, f"links: {seen['links']}")
    check(seen["answer"] == "provider answer #1 to: What is Loamz Data?", f"the page showed {seen['answer']!r}\n{seen['shown']}")
    posts = [r for r in seen["requests"] if r["method"] == "POST" and r["path"] == chat_path]
    check(len(posts) == 1 and posts[0]["status"] == 200, f"the page's calls: {posts}")
    check(len(provider_calls) == 1 and provider_calls[0]["messages"][-1]["content"] == "What is Loamz Data?", "the provider got the message")
    step(f"the page showed '{seen['answer']}' (the provider was asked once, with the typed message)")
    step("every call the page made to the door: " + ", ".join(sorted({f"{r['method']} {r['path'].split('?')[0]} {r['status']}" for r in seen['requests']})))

    # 4. It is counted under ana: the call list and the usage (the rollup runs every 2 s here).
    for _ in range(40):
        usage = call("GET", f"{G}/usage?by=person", ana)[1]
        if usage["total"]["requests"] >= 1:
            break
        time.sleep(0.5)
    ana_id = "user:" + call("GET", "/api/v1/me", ana)[1]["subject"]
    check(usage["total"]["requests"] == 1 and usage["items"][0]["key"] == ana_id and usage["items"][0]["input_tokens"] == 10 and usage["items"][0]["output_tokens"] == 5, f"usage: {usage}")
    traced = call("GET", f"{G}/traces", ana)[1]["items"]
    check(len(traced) == 1 and traced[0]["endpoint"] == "assistant" and traced[0]["person"] == ana_id and traced[0]["status"], f"calls: {traced}")
    step(f"counted under ana: usage {usage['total']['requests']} request, {usage['items'][0]['input_tokens']} tokens in and {usage['items'][0]['output_tokens']} out; the call list names {traced[0]['person'] == ana_id and 'ana'}")

    # 5. Bob in the page: the picker offers nothing; his call from the page stays 404 even with the endpoint named.
    seen = browser(pb, experiment, prompt="let me in", pick="assistant")
    check(seen["options"] == [] and seen["answer"] == "", f"bob's picker: {seen['options']} {seen['answer']!r}")
    check(len(provider_calls) == 1, "bob's page did not reach the provider")
    step("MLflow's Playground as bob: the endpoint picker offers nothing; the provider was not asked")
    call("PUT", f"{G}/endpoints/{call('GET', f'{G}/endpoints', ana)[1]['items'][0]['id']}/access", ana, {"principals": [{"principal": bob_id}]})
    seen = browser(pb, experiment, prompt="now I may", pick="assistant")
    check(seen["options"] == ["assistant"] and seen["answer"] == "provider answer #2 to: now I may", f"bob with access: {seen['options']} {seen['answer']!r}")
    step("given access, bob's picker offers 'assistant' and the page shows the provider's answer")
    call("PUT", f"{G}/endpoints/{call('GET', f'{G}/endpoints', ana)[1]['items'][0]['id']}/access", ana, {"principals": []})
    seen = browser(pb, experiment, prompt="and now I may not", pick="assistant")
    check(seen["options"] == [] and len(provider_calls) == 2, f"access taken away: {seen['options']}")
    step("access taken away: the picker is empty again")

    # 6. After a budget is used up, the next call from the page is refused (and the provider is not asked).
    for _ in range(40):
        if call("GET", f"{G}/usage?by=person", ana)[1]["total"]["requests"] >= 2:
            break
        time.sleep(0.5)
    call("PUT", f"{G}/budgets", ana, {"scope": "person", "target": ana_id, "amount_usd": 0.000001, "period": "day", "action": "reject"})
    seen = browser(pa, experiment, prompt="one more", pick="assistant")
    check(seen["answer"] == "" and "budget" in seen["shown"], f"over budget the page showed: {seen['shown'][:500]!r}")
    check(len(provider_calls) == 2, "the provider was not asked over the budget")
    refused = [r for r in seen["requests"] if r["method"] == "POST" and r["path"] == chat_path]
    check(len(refused) == 1 and refused[0]["status"] == 429, f"the page's call: {refused}")
    step("budget used up: the page's next message got 429 and the page says so; the provider was not asked")

    print("PASS", flush=True)


try:
    main()
finally:
    stop()
