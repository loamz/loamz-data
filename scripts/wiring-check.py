#!/usr/bin/env python3
"""Checks that the services Loamz Data depends on are wired the way the code expects, and that the deploy repo agrees with the server.

  scripts/wiring-check.py            static checks (code against ../loamz-deploy) and live checks (the dev stack, if it is up)

Prints one line per check: ok, FAIL, or skip (a service that is not running is skipped, not failed). Exit 1 if anything fails.
Standard library only; reads nothing secret except the development stack's well-known development passwords.
"""
import json, os, re, subprocess, sys, urllib.error, urllib.parse, urllib.request

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
DEPLOY = os.path.abspath(os.path.join(ROOT, "..", "loamz-deploy"))
KC, BAO, S3, MLFLOW = "http://127.0.0.1:8082", "http://127.0.0.1:8200", "http://127.0.0.1:9000", os.environ.get("LOAMZ_DATA_MLFLOW_URL", "http://127.0.0.1:5100/mlflow-ui")
results: list[tuple[str, str, str]] = []


def say(state: str, name: str, why: str = "") -> None:
    results.append((state, name, why))
    print(f"{state:<5} {name}" + (f": {why}" if why else ""))


def read(path: str) -> str:
    try:
        return open(path, encoding="utf-8").read()
    except OSError:
        return ""


def http(method: str, url: str, headers: dict | None = None, data: bytes | None = None, form: dict | None = None):
    if form is not None:
        data = urllib.parse.urlencode(form).encode()
        headers = {**(headers or {}), "Content-Type": "application/x-www-form-urlencoded"}
    req = urllib.request.Request(url, data=data, headers=headers or {}, method=method)
    try:
        with urllib.request.urlopen(req, timeout=5) as r:
            body = r.read()
            return r.status, (json.loads(body) if body[:1] in (b"{", b"[") else body.decode(errors="replace"))
    except urllib.error.HTTPError as e:
        return e.code, None
    except (urllib.error.URLError, TimeoutError, ConnectionError):
        return 0, None


def walk(root: str, suffixes: tuple[str, ...]):
    for base, dirs, files in os.walk(root):
        dirs[:] = [d for d in dirs if d not in {".git", "node_modules", "target", "__pycache__", ".venv"}]
        for f in files:
            if f.endswith(suffixes):
                yield os.path.join(base, f)


# ---------------------------------------------------------------------------------------------------------------- static
def static() -> None:
    if not os.path.isdir(DEPLOY):
        say("skip", "deploy repo", f"{DEPLOY} is not here")
        return
    settings = read(f"{ROOT}/server/server/src/kernel/settings.rs")
    known = set(re.findall(r"LOAMZ_DATA_[A-Z0-9_]+", settings)) | {
        n for p in walk(f"{ROOT}/server/server/src", (".rs",)) for n in re.findall(r"LOAMZ_DATA_[A-Z0-9_]+", read(p))
    }
    template = read(f"{DEPLOY}/roles/data/templates/settings.env.j2")
    set_by_deploy = set(re.findall(r"^(LOAMZ_DATA_[A-Z0-9_]+)=", template, re.M))
    unknown = sorted(set_by_deploy - known)
    say("ok" if not unknown else "FAIL", "deploy sets only settings the server reads", ", ".join(unknown) if unknown else "")

    # What the server cannot start without: a database, an issuer, the bucket and its secret references, the directory secret, OpenBao.
    needed = ["LOAMZ_DATA_DATABASE_URL", "LOAMZ_DATA_OIDC_ISSUER", "LOAMZ_DATA_BUCKET", "LOAMZ_DATA_BUCKET_ENDPOINT", "LOAMZ_DATA_BUCKET_KEY_ID_REF",
              "LOAMZ_DATA_BUCKET_SECRET_REF", "LOAMZ_DATA_DIRECTORY_SECRET_REF", "LOAMZ_DATA_OPENBAO_ADDR", "LOAMZ_DATA_LISTEN"]
    lacking = [n for n in needed if n not in set_by_deploy]
    say("ok" if not lacking else "FAIL", "deploy sets what the server needs to start", ", ".join(lacking) if lacking else "")

    # An OpenBao login: a role id and secret id file (production) or a token file (development), never both missing.
    login = {"LOAMZ_DATA_OPENBAO_ROLE_ID", "LOAMZ_DATA_OPENBAO_SECRET_ID_FILE"} <= set_by_deploy
    say("ok" if login else "FAIL", "deploy gives the server an OpenBao AppRole login")

    # Each secret the server reads by reference is written to OpenBao by the deploy repo at that path.
    refs = re.findall(r"loamz-data/[a-z-]+#[a-z_]+", template + read(f"{DEPLOY}/roles/data/defaults/main.yml"))
    deploy_text = "\n".join(read(p) for p in walk(f"{DEPLOY}/roles", (".yml", ".j2", ".py", ".sh")))
    for ref in sorted(set(refs)):
        path = ref.split("#")[0]
        leaf = path.split("/")[-1]
        written = f"secret/data/{path}" in deploy_text or re.search(rf"path: {leaf}\b", deploy_text) is not None
        say("ok" if written else "FAIL", f"deploy writes the secret {ref} to OpenBao")

    # The Keycloak clients the server relies on exist in the deploy repo, with the right shape.
    product = read(f"{DEPLOY}/products/data.yml")
    for client in ("loamz-data", "loamz-data-directory"):
        say("ok" if re.search(rf"id: {client}\b", product) else "FAIL", f"deploy defines the Keycloak client {client}")
    say("ok" if "accepts_exchange_from: [loamz-agents]" in product else "FAIL", "deploy lets loamz-agents exchange tokens for Data")
    kc_text = "\n".join(read(p) for p in walk(f"{DEPLOY}/roles/keycloak", (".py", ".j2", ".yml", ".json")))
    for role in ("manage-users", "manage-realm", "platform-admin"):
        say("ok" if role in kc_text or role in product else "FAIL", f"deploy gives Keycloak the role {role} the server uses")

    # MLflow: on in deploy means the server is told where it is, on the same port the service listens on.
    ml_port = re.search(r"loamz_mlflow_port:\s*(\d+)", read(f"{DEPLOY}/roles/mlflow/defaults/main.yml"))
    wired = "LOAMZ_DATA_MLFLOW_URL=http://127.0.0.1:{{ loamz_mlflow_port" in template
    say("ok" if wired and ml_port else "FAIL", "deploy points the server at its MLflow", f"port {ml_port.group(1)}" if ml_port else "no port")

    # MLflow runs with its own roles under /mlflow-ui, and the server reaches it there and signs with the same door key (proposal 0013).
    unit = read(f"{DEPLOY}/roles/mlflow/templates/mlflow.service.j2")
    say("ok" if "--static-prefix /mlflow-ui" in unit and "--enable-workspaces" in unit and "--app-name basic-auth" in unit else "FAIL", "deploy starts MLflow with its own roles, workspaces and the /mlflow-ui prefix")
    say("ok" if "loamz_mlflow_port | default(5000) }}/mlflow-ui" in template and "LOAMZ_DATA_MLFLOW_DOOR_KEY_REF=" in template else "FAIL", "deploy tells the server MLflow's prefix and where the door key is")
    say("ok" if "/mlflow-ui/*" in read(f"{DEPLOY}/roles/caddy/templates/Caddyfile.j2") else "FAIL", "deploy sends /mlflow-ui/ to the Data server")

    # Development runs the same wiring as production, or says where it differs.
    dev = read(f"{ROOT}/scripts/dev.sh")
    say("ok" if "LOAMZ_DATA_MLFLOW_URL" in dev else "FAIL", "scripts/dev.sh points the server at an MLflow (else the console's MLflow screens fail)")


# ------------------------------------------------------------------------------------------------------------------ live
def live() -> None:
    code, disc = http("GET", f"{KC}/realms/loamz/.well-known/openid-configuration")
    if code != 200:
        say("skip", "Keycloak", "not running on 8082 (docker compose -f deploy/dev/compose.yml up -d)")
    else:
        say("ok", "Keycloak serves the realm loamz", disc["issuer"])
        say("ok" if disc.get("end_session_endpoint") else "FAIL", "Keycloak can end sessions (sign-out)")
        code, tok = http("POST", f"{KC}/realms/master/protocol/openid-connect/token",
                         form={"grant_type": "password", "client_id": "admin-cli", "username": "admin", "password": "admin-dev-only"})
        if code != 200:
            say("skip", "Keycloak admin checks", "the development admin login did not work")
        else:
            auth = {"Authorization": "Bearer " + tok["access_token"]}
            _, clients = http("GET", f"{KC}/admin/realms/loamz/clients?max=200", auth)
            ids = {c["clientId"]: c for c in clients or []}
            for name in ("loamz-data", "loamz-data-directory", "loamz-agents", "loamz-openbao"):
                say("ok" if name in ids else "FAIL", f"realm has the client {name}")
            d = ids.get("loamz-data-directory")
            if d:
                _, sa = http("GET", f"{KC}/admin/realms/loamz/clients/{d['id']}/service-account-user", auth)
                rm = ids.get("realm-management")
                _, roles = http("GET", f"{KC}/admin/realms/loamz/users/{sa['id']}/role-mappings/clients/{rm['id']}", auth) if sa and rm else (0, [])
                have = {r["name"] for r in roles or []}
                missing = {"manage-users", "manage-realm"} - have
                say("ok" if not missing else "FAIL", "the directory client may create people and organizations", ", ".join(sorted(missing)) or "")
            u = ids.get("loamz-data")
            if u:
                uris = u.get("redirectUris", [])
                say("ok" if any("5180" in x for x in uris) else "FAIL", "client loamz-data allows the console at localhost:5180", ", ".join(uris[:3]))

    code, _ = http("GET", f"{BAO}/v1/sys/health")
    if code == 0:
        say("skip", "OpenBao", "not running on 8200")
    else:
        say("ok" if code == 200 else "FAIL", "OpenBao is initialized and unsealed", f"status {code}")
        token = read(f"{ROOT}/.dev/openbao-token").strip()
        for path in ("loamz-data/bucket", "loamz-data/directory"):
            code, got = http("GET", f"{BAO}/v1/secret/data/{path}", {"X-Vault-Token": token})
            say("ok" if code == 200 else "FAIL", f"the server's OpenBao login reads {path}", "" if code == 200 else f"status {code}")

    code, _ = http("GET", f"{S3}/health")
    say("skip" if code == 0 else ("ok" if code == 200 else "FAIL"), "RustFS answers (the bucket's home in development)", "" if code else "not running on 9000")

    try:
        pg = subprocess.run(["docker", "exec", "loamz-data-dev-postgres-1", "pg_isready", "-U", "data"], capture_output=True, text=True, timeout=10)
        say("ok" if pg.returncode == 0 else "FAIL", "Postgres accepts connections", pg.stdout.strip())
    except (OSError, subprocess.TimeoutExpired):
        say("skip", "Postgres", "docker is not available")

    code, _ = http("GET", "http://127.0.0.1:8020/readyz")
    if code == 0:
        say("skip", "the Data server", "not running on 8020 (scripts/dev.sh)")
    else:
        say("ok" if code == 200 else "FAIL", "the Data server reports ready (database, OpenBao and the bucket reachable)", f"status {code}")
    if MLFLOW:
        code, _ = http("GET", f"{MLFLOW}/health")
        say("ok" if code == 200 else "FAIL", "MLflow answers at LOAMZ_DATA_MLFLOW_URL", MLFLOW)
    else:
        say("skip", "MLflow", "LOAMZ_DATA_MLFLOW_URL is not set in this shell")


if __name__ == "__main__":
    print("== static: the code against the deploy repo")
    static()
    print("== live: the development stack")
    live()
    failed = [r for r in results if r[0] == "FAIL"]
    print(f"\n{len(results) - len(failed)} not failing, {len(failed)} FAIL")
    sys.exit(1 if failed else 0)
