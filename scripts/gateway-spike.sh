#!/usr/bin/env bash
# The spike of proposal 0015: MLflow's AI Gateway under Loamz's access control. Starts MLflow the way Loamz runs it (scripts/lib-mlflow.sh) with the
# key-encryption passphrase from the environment (in production from OpenBao) and a fake model provider on loopback, then checks who may do what.
set -euo pipefail
cd "$(dirname "$0")/.."
PY=$HOME/.cache/loamz/mlflow-venv/bin/python
D=$(mktemp -d)
pids=()
trap 'for p in "${pids[@]}"; do kill -- -"$p" 2>/dev/null || kill "$p" 2>/dev/null || true; done; sleep 1; rm -rf "$D"' EXIT
free_port() { python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
mp=$(free_port); pp=$(free_port)
cat >"$D/provider.py" <<'PYEOF'
import json, sys
from http.server import BaseHTTPRequestHandler, HTTPServer
class H(BaseHTTPRequestHandler):
    def do_POST(self):
        self.rfile.read(int(self.headers.get("content-length", 0)))
        body = json.dumps({"id": "x", "object": "chat.completion", "created": 1, "model": "gpt-4o-mini", "choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": "fake answer"}}], "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}}).encode()
        self.send_response(200); self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(body))); self.end_headers(); self.wfile.write(body)
    def log_message(self, *a): pass
import ssl
srv = HTTPServer(("127.0.0.1", int(sys.argv[1])), H)
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); ctx.load_cert_chain(sys.argv[2], sys.argv[3])
srv.socket = ctx.wrap_socket(srv.socket, server_side=True)
srv.serve_forever()
PYEOF
# MLflow only talks to https providers (a secret's api_base must be https): the fake one has a certificate of its own, trusted by MLflow's process only.
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=localhost -addext "subjectAltName=DNS:localhost,IP:127.0.0.1" -keyout "$D/key.pem" -out "$D/cert.pem" 2>/dev/null
setsid "$PY" "$D/provider.py" "$pp" "$D/cert.pem" "$D/key.pem" & pids+=($!)
# The key-encryption passphrase: in production MLflow is given it from OpenBao at start. A private provider address is allowed only for this fake one.
export MLFLOW_CRYPTO_KEK_PASSPHRASE=$(head -c 48 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 40) MLFLOW_GATEWAY_API_BASE_ALLOW_PRIVATE_IPS=true SSL_CERT_FILE=$D/cert.pem REQUESTS_CA_BUNDLE=$D/cert.pem
source scripts/lib-mlflow.sh
mlflow_native "$D/mlflow" "$mp" "$PY"; pids+=("$MLFLOW_PID")
for _ in $(seq 60); do curl -s -o /dev/null "http://127.0.0.1:$mp/mlflow-ui/health" && break; sleep 1; done
"$PY" scripts/gateway_spike.py "$mp" "$pp" "$D/mlflow"
