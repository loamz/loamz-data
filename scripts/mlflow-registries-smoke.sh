#!/usr/bin/env bash
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
if [ -z "${HEAVY_INSIDE:-}" ]; then HEAVY_INSIDE=1 exec scripts/heavy.sh "$0" "$@"; fi
if [ -z "${LOAMZ_DEV_ACCOUNTS:-}" ]; then
  LOAMZ_DEV_ACCOUNTS="$PWD/.dev/accounts.json"
  [ -f "$LOAMZ_DEV_ACCOUNTS" ] || LOAMZ_DEV_ACCOUNTS="$(cd "$(git rev-parse --git-common-dir)/.." && pwd)/.dev/accounts.json"
fi
[ -f "$LOAMZ_DEV_ACCOUNTS" ] || { echo "smoke: no accounts.json; run python3 deploy/dev/seed.py first" >&2; exit 2; }
export LOAMZ_DEV_ACCOUNTS
MLFLOW_PY=$HOME/.cache/loamz/mlflow-venv/bin/python

free_port() { python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
run=$(mktemp -d "${TMPDIR:-/tmp}/loamz-registries-smoke-XXXXXX")
api_port=$(free_port); flight_port=$(free_port); mlflow_port=$(free_port)
api=http://127.0.0.1:$api_port
BIN=${LOAMZ_BIN_DIR:-${CARGO_TARGET_DIR:-target}/debug}
cargo build -p loamz-data-server
cp "$BIN/loamz-data" "$run/loamz-data"

pids=()
stop() {
  for p in "${pids[@]}"; do kill -- "-$p" 2>/dev/null || kill "$p" 2>/dev/null || true; done
  rm -rf "$run"
}
trap stop EXIT
wait_for() {
  local url=$1 pid=$2 limit=$3 log=$4 name=$5 waited=0
  until curl -fs --max-time 2 -o /dev/null "$url"; do
    if ! kill -0 "$pid" 2>/dev/null; then echo "smoke: $name stopped" >&2; tail -20 "$log" >&2; exit 4; fi
    if [ "$waited" -ge $((limit * 5)) ]; then echo "smoke: $name timeout" >&2; exit 5; fi
    sleep 0.2; waited=$((waited + 1))
  done
}

vault() { curl -sf --max-time 5 -o /dev/null -X POST -H "X-Vault-Token: loamz-dev-only" -d "$2" "http://127.0.0.1:8200/v1/secret/data/loamz-data/smoke/$1" || { echo "smoke: OpenBao is not running" >&2; exit 2; }; }
mkdir -p "$run/bao"
printf %s loamz-dev-only >"$run/bao/token"
vault bucket '{"data": {"key_id": "loamz-dev", "secret": "loamz-dev-only"}}'

source scripts/lib-mlflow.sh
mlflow_native "$run/mlflow" "$mlflow_port" "$MLFLOW_PY"
pids+=("$MLFLOW_PID")
wait_for "http://127.0.0.1:$mlflow_port/mlflow-ui/health" "$MLFLOW_PID" 60 "$run/mlflow/mlflow.log" "MLflow"
vault mlflow "{\"data\": {\"door_key\": \"$(cat "$run/mlflow/door.key")\", \"kek\": \"$(cat "$run/mlflow/kek")\"}}"
export LOAMZ_DATA_MLFLOW_DOOR_KEY_REF=loamz-data/smoke/mlflow#door_key LOAMZ_DATA_GATEWAY_KEK_REF=loamz-data/smoke/mlflow#kek
env LOAMZ_DATA_LISTEN=127.0.0.1:$api_port LOAMZ_DATA_FLIGHT_LISTEN=127.0.0.1:$flight_port LOAMZ_DATA_DATABASE_URL="sqlite:$run/data.db?mode=rwc" \
  LOAMZ_DATA_MLFLOW_URL=http://127.0.0.1:$mlflow_port/mlflow-ui LOAMZ_DATA_BUCKET=loamz-data LOAMZ_DATA_BUCKET_ENDPOINT=http://127.0.0.1:9000 \
  LOAMZ_DATA_BUCKET_STS_ENDPOINT=http://127.0.0.1:9000 LOAMZ_DATA_AGENT_CLIENTS=loamz-agents LOAMZ_DATA_OPENBAO_ADDR=http://127.0.0.1:8200 \
  LOAMZ_DATA_OPENBAO_TOKEN_FILE="$run/bao/token" LOAMZ_DATA_BUCKET_KEY_ID_REF=loamz-data/smoke/bucket#key_id LOAMZ_DATA_BUCKET_SECRET_REF=loamz-data/smoke/bucket#secret \
  LOAMZ_DATA_DIRECTORY_SECRET_REF=loamz-data/directory#secret LOAMZ_DATA_OIDC_ISSUER=http://127.0.0.1:8082/realms/loamz \
  LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV=true LOAMZ_DATA_STORAGE_ALLOW_PRIVATE=true LOAMZ_DATA_RATE_LIMIT_PER_MINUTE=100000 LOAMZ_DATA_RATE_LIMIT_BURST=5000 \
  setsid "$run/loamz-data" serve >"$run/server.log" 2>&1 &
pids+=($!)
wait_for "$api/readyz" "${pids[-1]}" 60 "$run/server.log" "the server"

timeout 120 "$MLFLOW_PY" scripts/mlflow-registries-smoke.py "$api"
