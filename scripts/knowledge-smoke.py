#!/usr/bin/env python3
"""A knowledge base indexed for real, end to end: its own server (a fresh database, free ports), its own MLflow with the AI gateway and its own roles, a
compute agent whose sandbox is gVisor, and a volume of Markdown, HTML, PDF and Word files. Creates a knowledge base with a hybrid, a tree and a graph
strategy, indexes it (the job runs in the sandbox, the server embeds and reads the graph through the gateway as the person who asked), shows what it
holds and what it left out, searches with each strategy, and shows that bob, who has no grant on the source, gets nothing until he is given one.

The model provider is a small OpenAI-compatible server inside this script (https on loopback, as MLflow insists): the one thing here that is not real, as
in the tests; everything else is the product. Needs the dev containers up (docker compose -f deploy/dev/compose.yml up -d: Keycloak, OpenBao, RustFS),
`python3 deploy/dev/seed.py` run once (people), MLflow with `mlflow[auth]` in ~/.cache/loamz/mlflow-venv, gVisor (scripts/fetch-runsc.sh), and a sandbox
filesystem that has pypdf and python-docx (server/runner/rootfs/build.sh <folder>; say which with LOAMZ_ROOTFS), and uv (it seeds a table).

  scripts/heavy.sh scripts/knowledge-smoke.py          LOAMZ_BIN_DIR=<folder with loamz-data and loamz-runner>  (default target/debug)
                                                       LOAMZ_ROOTFS=<sandbox filesystem>  (default ~/.cache/loamz/rootfs)
                                                       LOAMZ_PLATFORM=ptrace (default; rootless machines)  KEEP_RUN=1 keeps the run folder

It uses the dev OpenBao for secrets, under a path of its own, and the dev RustFS bucket under prefixes of its own (new ids): the dev stack's ports and data
are not touched. Standard library only."""
import hashlib, http.server, io, json, os, shutil, signal, socket, ssl, subprocess, sys, tempfile, threading, time, urllib.error, urllib.request, zipfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
CACHE = os.path.expanduser("~/.cache/loamz")
BIN = os.path.join(ROOT, os.environ.get("LOAMZ_BIN_DIR", "target/debug"))
ROOTFS = os.path.expanduser(os.environ.get("LOAMZ_ROOTFS", f"{CACHE}/rootfs"))
MLFLOW_PY = f"{CACHE}/mlflow-venv/bin/python"
BAO, S3 = "http://127.0.0.1:8200", "http://127.0.0.1:9000"
run_id = hashlib.sha256(os.urandom(8)).hexdigest()[:8]
work = tempfile.mkdtemp(prefix="loamz-knowledge-smoke-")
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
    for name in ("server.log", "agent.log", "mlflow/mlflow.log"):
        path = os.path.join(work, name)
        if os.path.exists(path):
            print(f"--- tail of {name}", flush=True)
            print(open(path, errors="replace").read()[-1500:], flush=True)
    sys.exit(1)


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
        bao("DELETE", f"/v1/secret/metadata/loamz-data/knowledge-smoke-{run_id}")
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


# ---- the model provider: OpenAI-compatible, https on loopback, test only --------------------------------------------------------------------------------
DIMS = 64
provider_calls = {"embeddings": 0, "texts": 0, "chat": 0}


def vector(text: str) -> list[float]:
    v = [0.0] * DIMS
    for word in "".join(c.lower() if c.isalnum() else " " for c in text).split():
        v[int(hashlib.sha256(word.encode()).hexdigest(), 16) % DIMS] += 1.0
    norm = max(sum(x * x for x in v) ** 0.5, 1.0)
    return [x / norm for x in v]


def entities_of(passage: str) -> list[str]:
    """The test provider's "model": capitalised words that are not the start of a sentence are the entities."""
    found, previous = [], ""
    for word in passage.replace("\n", " ").split():
        clean = word.strip(".,:;()#")
        if clean[:1].isupper() and len(clean) > 2 and not previous.endswith((".", ":", "#")) and previous and clean not in found:
            found.append(clean)
        previous = word
    return found[:6]


class Provider(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
        if self.path.endswith("/embeddings"):
            texts = body["input"] if isinstance(body["input"], list) else [body["input"]]
            provider_calls["embeddings"] += 1
            provider_calls["texts"] += len(texts)
            out = {"object": "list", "model": body.get("model", ""), "usage": {"prompt_tokens": 1, "total_tokens": 1},
                   "data": [{"object": "embedding", "index": i, "embedding": vector(t)} for i, t in enumerate(texts)]}
        else:
            provider_calls["chat"] += 1
            passage = body["messages"][-1]["content"]
            names = entities_of(passage)
            answer = {"entities": [{"name": n, "type": "thing"} for n in names],
                      "relations": [{"source": names[i], "relation": "appears with", "target": names[i + 1]} for i in range(len(names) - 1)]}
            out = {"id": "x", "object": "chat.completion", "created": 1, "model": body.get("model", ""),
                   "choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": json.dumps(answer)}}],
                   "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}}
        data = json.dumps(out).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


# ---- the files, written with the standard library only ---------------------------------------------------------------------------------------------------
def make_pdf(pages: list[str]) -> bytes:
    objs = ["<< /Type /Catalog /Pages 2 0 R >>", f"<< /Type /Pages /Kids [{' '.join(f'{4 + 2 * i} 0 R' for i in range(len(pages)))}] /Count {len(pages)} >>",
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    for i, text in enumerate(pages):
        stream = "BT /F1 12 Tf 72 720 Td (%s) Tj ET" % text.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)") if text else ""
        objs.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {5 + 2 * i} 0 R >>")
        objs.append(f"<< /Length {len(stream)} >>\nstream\n{stream}\nendstream")
    out, offsets = b"%PDF-1.4\n", []
    for i, body in enumerate(objs, 1):
        offsets.append(len(out))
        out += f"{i} 0 obj\n{body}\nendobj\n".encode("latin-1")
    xref = len(out)
    out += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode() + b"".join(f"{o:010d} 00000 n \n".encode() for o in offsets)
    return out + f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()


def make_docx(paragraphs: list[tuple[str, str]]) -> bytes:
    w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
    esc = lambda t: t.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    body = "".join(f'<w:p>{f"<w:pPr><w:pStyle w:val={chr(34)}{style}{chr(34)}/></w:pPr>" if style else ""}<w:r><w:t>{esc(text)}</w:t></w:r></w:p>' for style, text in paragraphs)
    head = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    parts = {
        "[Content_Types].xml": head + '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>',
        "_rels/.rels": head + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
        "word/_rels/document.xml.rels": head + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>',
        "word/document.xml": head + f'<w:document xmlns:w="{w}"><w:body>{body}</w:body></w:document>',
        "word/styles.xml": head + f'<w:styles xmlns:w="{w}">' + "".join(f'<w:style w:type="paragraph" w:styleId="Heading{i}"><w:name w:val="heading {i}"/></w:style>' for i in range(1, 4)) + "</w:styles>",
    }
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        for name, data in parts.items():
            z.writestr(name, data)
    return buf.getvalue()


FILES = {
    "policies/leave.md": b"# Leave policy\n\n## Vacation\nEvery employee gets 25 days of paid vacation each year. Unused days carry over until March.\n\n## Sick leave\nSick leave is paid in full for up to ten days. Tell your manager Maria by nine in the morning.\n",
    "policies/expenses.md": b"# Expense policy\n\n## Receipts\nKeep every receipt over 25 dollars. Claims without a receipt are refused by Finance.\n\n## Limits\nMeals are refunded up to 40 dollars a day while travelling.\n",
    "pages/security.html": b"<html><head><style>h1 {color: red}</style><script>var secret = 'never indexed';</script></head><body><h1>Security</h1><h2>Passwords</h2><p>Rotate every password each 90 days and never share one by chat.</p><h2>Devices</h2><p>Lock your laptop when you step away. Report a lost device to Support at once.</p></body></html>",
    "pdf/travel.pdf": make_pdf(["Travel policy. Book every flight through Acme Travel.", "Economy class is the rule for flights under six hours. Hotels are booked by the Office team."]),
    "word/onboarding.docx": make_docx([("Heading1", "Onboarding"), ("Heading2", "First week"), ("", "On the first day Ana meets the new colleague and sets up the laptop together with Support."), ("Heading2", "Accounts"), ("", "Every new colleague gets a mailbox and a Loamz account from Ana.")]),
    "scans/receipt.pdf": make_pdf([""]),
    "media/logo.png": b"\x89PNG\r\n\x1a\n" + b"\0" * 64,
}


# ---- calls ------------------------------------------------------------------------------------------------------------------------------------------------------
def token(who):
    env = {**os.environ, "LOAMZ_DEV_ACCOUNTS": os.environ.get("LOAMZ_DEV_ACCOUNTS") or next(
        p for p in (f"{ROOT}/.dev/accounts.json", os.path.join(ROOT, "..", "loamz-data", ".dev", "accounts.json")) if os.path.exists(p))}
    return subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), who], text=True, env=env).strip()


def call(method, path, tok, body=None, raw=None, ok=(200, 201, 202, 204)):
    data = raw if raw is not None else (json.dumps(body).encode() if body is not None else None)
    req = urllib.request.Request(API + path, data=data, method=method, headers={"Authorization": "Bearer " + tok, **({"Content-Type": "application/json"} if body is not None else {})})
    try:
        with urllib.request.urlopen(req, timeout=120) as r:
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


def main():
    global mlflow_pid
    watchdog = threading.Timer(420, lambda: (print("FAIL: gave up after 7 minutes", flush=True), os._exit(2)))
    watchdog.daemon = True
    watchdog.start()
    for need in (f"{BIN}/loamz-data", f"{BIN}/loamz-runner", f"{CACHE}/runsc", f"{ROOTFS}/usr/local/bin/python3", MLFLOW_PY):
        check(os.path.exists(need), f"missing {need} (see the top of this script)")
    check(os.path.isdir(f"{ROOTFS}/usr/local/lib/python3.12/site-packages/pypdf") and os.path.isdir(f"{ROOTFS}/usr/local/lib/python3.12/site-packages/docx"),
          f"the sandbox filesystem {ROOTFS} has no pypdf and python-docx: build it with server/runner/rootfs/build.sh <folder> and say which with LOAMZ_ROOTFS")
    for name in ("bao", "mlflow", "agent"):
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

    # MLflow as Loamz runs it (its own roles and workspaces, the AI gateway); its keys go to a vault path of this run's own.
    menv = {**os.environ, "SSL_CERT_FILE": cert, "REQUESTS_CA_BUNDLE": cert, "MLFLOW_GATEWAY_API_BASE_ALLOW_PRIVATE_IPS": "true"}
    started = subprocess.run(["bash", "-c", 'source scripts/lib-mlflow.sh; mlflow_native "$1" "$2" "$3"; echo $MLFLOW_PID', "_", f"{work}/mlflow", str(MLFLOW_PORT), MLFLOW_PY],
                             cwd=ROOT, env=menv, capture_output=True, text=True, check=True)
    mlflow_pid = int(started.stdout.strip().splitlines()[-1])
    secret_path = f"loamz-data/knowledge-smoke-{run_id}/mlflow"
    bao("POST", f"/v1/secret/data/{secret_path}", {"data": {"door_key": open(f"{work}/mlflow/door.key").read(), "kek": open(f"{work}/mlflow/kek").read()}})
    wait_http(f"http://127.0.0.1:{MLFLOW_PORT}/mlflow-ui/health", 60, "MLflow")
    step(f"MLflow (its own roles, workspaces and AI gateway) is up on {MLFLOW_PORT}; the model provider answers on https://localhost:{PROVIDER_PORT}")

    env = {**os.environ, "LOAMZ_DATA_LISTEN": f"127.0.0.1:{API_PORT}", "LOAMZ_DATA_FLIGHT_LISTEN": f"127.0.0.1:{FLIGHT_PORT}", "LOAMZ_DATA_DATABASE_URL": f"sqlite:{work}/data.db?mode=rwc",
           "LOAMZ_DATA_MLFLOW_URL": f"http://127.0.0.1:{MLFLOW_PORT}/mlflow-ui", "LOAMZ_DATA_MLFLOW_DOOR_KEY_REF": f"{secret_path}#door_key", "LOAMZ_DATA_GATEWAY_KEK_REF": f"{secret_path}#kek",
           "LOAMZ_DATA_GATEWAY_SYNC_SECONDS": "3", "LOAMZ_DATA_BUCKET": "loamz-data", "LOAMZ_DATA_BUCKET_ENDPOINT": S3, "LOAMZ_DATA_BUCKET_STS_ENDPOINT": S3,
           "LOAMZ_DATA_BUCKET_KEY_ID_REF": "loamz-data/bucket#key_id", "LOAMZ_DATA_BUCKET_SECRET_REF": "loamz-data/bucket#secret", "LOAMZ_DATA_OPENBAO_ADDR": BAO,
           "LOAMZ_DATA_OPENBAO_TOKEN_FILE": f"{work}/bao/token", "LOAMZ_DATA_DIRECTORY_SECRET_REF": "loamz-data/directory#secret", "LOAMZ_DATA_OIDC_ISSUER": "http://127.0.0.1:8082/realms/loamz",
           "LOAMZ_DATA_AGENT_CLIENTS": "loamz-agents", "LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV": "true", "LOAMZ_DATA_STORAGE_ALLOW_PRIVATE": "true",
           "LOAMZ_DATA_RATE_LIMIT_PER_MINUTE": "100000", "LOAMZ_DATA_RATE_LIMIT_BURST": "5000"}
    procs.append(subprocess.Popen([f"{BIN}/loamz-data", "serve"], env=env, stdout=open(f"{work}/server.log", "w"), stderr=subprocess.STDOUT))
    wait_http(API + "/readyz", 60, "the server")

    ana, bob = token("ana"), token("bob")
    _, me = call("GET", "/api/v1/me", ana)
    org = next(o["id"] for o in me["orgs"] if o["alias"] == "acme")
    call("POST", f"/api/v1/orgs/{org}/account", ana, {}, ok=(201, 409))
    call("POST", f"/api/v1/orgs/{org}/workspaces", ana, {"name": "Smoke"}, ok=(201, 409))
    ws = next(x["id"] for x in call("GET", f"/api/v1/orgs/{org}/workspaces", ana)[1]["items"] if x["name"] == "Smoke")
    S = f"/api/v1/workspaces/{ws}"
    mk = lambda kind, parent, name: call("POST", f"{S}/securables", ana, {"kind": kind, "parent_id": parent, "name": name})[1]["id"]
    catalog = mk("catalog", "", "docs")
    schema = mk("schema", catalog, "main")
    volume = mk("volume", schema, "handbook")
    for path, data in FILES.items():
        call("PUT", f"{S}/volumes/{volume}/files/{path}", ana, raw=data)
    step(f"a volume docs.main.handbook holds {len(FILES)} files: {', '.join(sorted(FILES))}")

    # The compute: an agent that connects out and runs the indexing job in gVisor on the filesystem that has pypdf and python-docx.
    _, target = call("POST", f"{S}/compute/targets", ana, {"name": "this-machine", "max_memory_mb": 2048, "max_cpu_millis": 1000})
    open(f"{work}/agent.secret", "w").write(target["secret"])
    os.chmod(f"{work}/agent.secret", 0o600)
    aenv = {**os.environ, "LOAMZ_DATA_URL": API, "LOAMZ_AGENT_SECRET_FILE": f"{work}/agent.secret", "LOAMZ_RUNSC": f"{CACHE}/runsc", "LOAMZ_ROOTFS": ROOTFS,
            "LOAMZ_WORK": f"{work}/agent", "LOAMZ_PLATFORM": os.environ.get("LOAMZ_PLATFORM", "ptrace")}
    procs.append(subprocess.Popen([f"{BIN}/loamz-runner", "agent"], env=aenv, stdout=open(f"{work}/agent.log", "w"), stderr=subprocess.STDOUT))
    for _ in range(150):
        time.sleep(0.2)
        if call("GET", f"{S}/compute/targets", ana)[1]["items"][0]["online"]:
            break
    else:
        fail("the compute agent did not come online")
    step("the agent connected out and the compute is online (sandbox: " + os.path.basename(ROOTFS) + ")")

    # The AI gateway: a provider key and two endpoints, an embedding one and a chat one.
    G = f"{S}/gateway"
    # MLflow learns of a workspace when it is first used (any tracking call does it); managing the gateway before that is refused by MLflow.
    call("POST", f"{S}/mlflow/api/2.0/mlflow/experiments/search", ana, {"max_results": 1})
    call("POST", f"{G}/secrets", ana, {"name": "provider", "provider": "openai", "api_key": "sk-smoke-0123456789", "api_base": f"https://localhost:{PROVIDER_PORT}/v1"})
    for name, kind, model in (("embed", "embedding", "text-embedding-3-small"), ("extract", "chat", "gpt-4o-mini")):
        call("POST", f"{G}/endpoints", ana, {"name": name, "kind": kind, "models": [{"provider": "openai", "model": model, "secret": "provider"}]})
    step("the AI gateway has an embedding endpoint (embed) and a chat endpoint (extract)")

    definition = {"description": "The handbook", "sources": [{"kind": "volume", "path": "docs.main.handbook", "globs": ["*"]}],
                  "strategies": [{"kind": "hybrid", "chunk": {"size": 300, "overlap": 40}}, {"kind": "tree"}, {"kind": "graph", "extractor": "extract"}],
                  "refresh": {"mode": "manual"}, "embedding": "embed"}
    kb = mk_kb = call("POST", f"{S}/securables", ana, {"kind": "knowledge_base", "parent_id": schema, "name": "handbook_kb", "definition": definition})[1]["id"]
    K = f"{S}/knowledge/{kb}"
    t0 = time.time()
    _, queued = call("POST", f"{K}/index", ana, {})
    step(f"index queued (run {queued['id']})")
    shown = {}
    for _ in range(600):
        time.sleep(0.5)
        shown = call("GET", K, ana)[1]
        if shown["state"] in ("ready", "failed", "not_indexed") and shown["last_run"] and shown["last_run"]["state"] in ("succeeded", "failed"):
            break
    took = time.time() - t0
    run = call("GET", f"{S}/runs/{queued['id']}", ana)[1]
    if shown["state"] != "ready":
        print("   the job:", run.get("state"), run.get("error"))
        print("   its stderr:\n" + (run.get("stderr") or "")[-1500:])
        fail(f"the index did not finish ready: state {shown['state']}, last run {shown['last_run']}")
    last = shown["last_run"]
    step(f"state {shown['state']} after {took:.0f} s: {shown['documents']} documents, {shown['chunks']} chunks (the job ended {run['state']})")
    print(f"   left out: {last['left_out_count']}")
    for f in last["left_out"]:
        print(f"     {f['path']}: {f['reason']}")
    print(f"   the provider was asked for {provider_calls['texts']} embeddings in {provider_calls['embeddings']} calls and {provider_calls['chat']} graph passages")
    check(shown["documents"] == 5, f"expected 5 documents (2 Markdown, 1 HTML, 1 PDF, 1 Word), got {shown['documents']}")
    check({f["path"] for f in last["left_out"]} == {"scans/receipt.pdf", "media/logo.png"}, f"expected the scan and the image to be left out, got {last['left_out']}")
    check(provider_calls["texts"] >= shown["chunks"] and provider_calls["chat"] >= shown["chunks"], "every chunk was embedded and asked about through the gateway")

    def search(who, strategy, query, k=3):
        _, result = call("POST", f"{K}/search", who, {"query": query, "strategy": strategy, "k": k})
        return result["items"]

    def show(label, items):
        print(f"   {label}:")
        for item in items[:3]:
            print(f"     {item['path']} [{item['strategy']} {item['score']:.2f}] {item['text'][:70].strip()!r}")

    expectations = [("hybrid", "how many vacation days does an employee get", "policies/leave.md"), ("hybrid", "economy class for flights", "pdf/travel.pdf"),
                    ("tree", "passwords rotate", "pages/security.html"), ("tree", "first week laptop", "word/onboarding.docx"),
                    ("graph", "Ana", "word/onboarding.docx"), ("graph", "Acme", "pdf/travel.pdf")]
    for strategy, query, path in expectations:
        items = search(ana, strategy, query)
        show(f"ana, {strategy}: {query!r}", items)
        check(items and items[0]["path"] == path, f"{strategy} search {query!r} should put {path} first, got {[i['path'] for i in items]}")
    step("search found the right file with each strategy (Markdown, HTML, PDF and Word)")

    # A table is a source too: each row is a document, read from the runner's copy of the table.
    seed = subprocess.run(["uv", "run", "--quiet", "--script", os.path.join(ROOT, "scripts/iceberg_seed.py"), API + S + "/iceberg", "docs", "main.notes", "id BIGINT, body VARCHAR"],
                          input=json.dumps([[1, "Parking is free for staff in the north garage."], [2, "The canteen closes at three."]]), text=True,
                          capture_output=True, env={**os.environ, "LZ_TOKEN": ana})
    check(seed.returncode == 0, "seeding docs.main.notes: " + seed.stderr[-400:])
    notes = {"description": "Notes", "sources": [{"kind": "table", "path": "docs.main.notes", "text_column": "body", "id_column": "id"}],
             "strategies": [{"kind": "hybrid", "chunk": {"size": 300, "overlap": 40}}], "refresh": {"mode": "manual"}, "embedding": "embed"}
    TK = f"{S}/knowledge/" + call("POST", f"{S}/securables", ana, {"kind": "knowledge_base", "parent_id": schema, "name": "notes_kb", "definition": notes})[1]["id"]
    _, queued_table = call("POST", f"{TK}/index", ana, {})
    for _ in range(600):
        time.sleep(0.5)
        table_kb = call("GET", TK, ana)[1]
        if table_kb["state"] in ("ready", "failed", "not_indexed") and table_kb["last_run"] and table_kb["last_run"]["state"] in ("succeeded", "failed"):
            break
    table_run = call("GET", f"{S}/runs/{queued_table['id']}", ana)[1]
    check(table_kb["state"] == "ready" and table_kb["documents"] == 2, f"a table of 2 rows should index as 2 documents: {table_kb['state']}, {table_kb.get('documents')}, {(table_run.get('stderr') or '')[-800:]}")
    _, found = call("POST", f"{TK}/search", ana, {"query": "where can staff park", "strategy": "hybrid", "k": 1})
    check(found["items"] and "north garage" in found["items"][0]["text"], f"search over the table's rows: {found['items']}")
    step(f"a table source (docs.main.notes) indexed as {table_kb['documents']} documents, one per row, and search found the row about parking")

    # bob may see the knowledge base but has no grant on its source: nothing comes back, and the gateway is not asked.
    bob_id = "user:" + call("GET", "/api/v1/me", bob)[1]["subject"]
    call("PUT", f"{S}/members", ana, {"principal": bob_id, "role": "user"})
    call("PUT", f"{S}/securables/{kb}/grants", ana, {"principal": bob_id, "role": "reader"})
    before = provider_calls["embeddings"]
    nothing = {s: search(bob, s, "vacation days") for s in ("hybrid", "tree", "graph")}
    outline = call("GET", f"{K}/outline", bob)[1]["items"]
    some_node = call("GET", f"{K}/outline", ana)[1]["items"][0]
    section = call("GET", f"{K}/section?path={urllib.request.quote(some_node['path'], safe='')}&node_id={some_node['node_id']}", bob, ok=(404,))[0]
    check(all(v == [] for v in nothing.values()) and outline == [] and section == 404, f"bob must get nothing: {nothing} {outline} {section}")
    check(provider_calls["embeddings"] == before, "nothing bob may read: the model is not asked")
    step("bob, with no grant on the source, gets nothing from hybrid, tree and graph search or the outline, and a 404 for a section")
    call("PUT", f"{S}/securables/{volume}/grants", ana, {"principal": bob_id, "role": "reader"})
    endpoint_id = next(e["id"] for e in call("GET", f"{G}/endpoints", ana)[1]["items"] if e["name"] == "embed")
    call("PUT", f"{G}/endpoints/{endpoint_id}/access", ana, {"principals": [{"principal": bob_id}]})
    items = search(bob, "hybrid", "how many vacation days does an employee get")
    check(items and items[0]["path"] == "policies/leave.md", f"with a grant on the source (and use of the embedding endpoint) bob sees results, got {items}")
    step("given a grant on the source (and use of the embedding endpoint), bob gets the same answer")
    print("PASS", flush=True)


try:
    main()
finally:
    stop()
