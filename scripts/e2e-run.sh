#!/usr/bin/env bash
# The browser end-to-end test, as one command, from any worktree: it starts its own server (a fresh database in a per-run folder, a free
# port), seeds it through the real API (scripts/e2e-seed.py: the workspace Main, the table nyc.main.trips, one compute target), starts a
# runner for that compute and the web app, runs web/e2e/workflow.spec.mjs, and always stops what it started. It leaves nothing behind.
# It takes the shared build lock. Only the web app's port 5180 is fixed (Keycloak only knows localhost:5180), so one run at a time.
#   scripts/e2e-run.sh
# Needs the dev containers up (docker compose -f deploy/dev/compose.yml up -d) and `python3 deploy/dev/seed.py` run once on this computer
# (people for Keycloak); a worktree without its own .dev/accounts.json uses the main checkout's.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
if [ -z "${HEAVY_INSIDE:-}" ]; then HEAVY_INSIDE=1 exec scripts/heavy.sh "$0" "$@"; fi
if ss -ltn "sport = :5180" 2>/dev/null | grep -q LISTEN; then
  echo "e2e: port 5180 is in use by:" >&2
  ss -ltnp "sport = :5180" 2>/dev/null | tail -n +2 >&2
  echo "e2e: that is a leftover (or a stack you started by hand); stop it and run again." >&2
  exit 3
fi
if [ -z "${LOAMZ_DEV_ACCOUNTS:-}" ]; then
  LOAMZ_DEV_ACCOUNTS="$PWD/.dev/accounts.json"
  [ -f "$LOAMZ_DEV_ACCOUNTS" ] || LOAMZ_DEV_ACCOUNTS="$(cd "$(git rev-parse --git-common-dir)/.." && pwd)/.dev/accounts.json"
fi
[ -f "$LOAMZ_DEV_ACCOUNTS" ] || { echo "e2e: no accounts.json; run python3 deploy/dev/seed.py first" >&2; exit 2; }
export LOAMZ_DEV_ACCOUNTS
MLFLOW_PY=$HOME/.cache/loamz/mlflow-venv/bin/python
[ -x "$MLFLOW_PY" ] || { echo "e2e: no MLflow at $MLFLOW_PY (the smoke's tool venv)" >&2; exit 2; }

free_port() { python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
run=$(mktemp -d "${TMPDIR:-/tmp}/loamz-e2e-XXXXXX")
api_port=$(free_port); flight_port=$(free_port); mlflow_port=$(free_port); airflow_port=$(free_port)
api=http://127.0.0.1:$api_port
BIN=${LOAMZ_BIN_DIR:-target/debug}
[ -x "$BIN/loamz-data" ] && [ -x "$BIN/loamz-runner" ] || cargo build -p loamz-data-server -p loamz-runner
# SQL runs in a warm sandbox worker (loamz-worker with libduckdb.so beside it): this tree's, else the main checkout's (`make worker` builds it).
main_tree="$(cd "$(git rev-parse --git-common-dir)/.." && pwd)"
worker=""
for d in "$PWD/$BIN" "$main_tree/target/debug" "$main_tree/target/release"; do
  if [ -x "$d/loamz-worker" ] && [ -f "$d/libduckdb.so" ]; then worker="$d/loamz-worker"; break; fi
done
[ -n "$worker" ] || { echo "e2e: no loamz-worker; run scripts/heavy.sh make worker, then copy it and libduckdb.so to target/debug" >&2; exit 2; }
export LOAMZ_WORKER_BIN="$worker"
[ -d web/node_modules ] || (cd web && pnpm install --frozen-lockfile)

pids=()
stop() {
  docker rm -f $(docker ps -aq --filter label=loamz.ide=1) >/dev/null 2>&1 || true
  docker compose -f deploy/dev/compose.yml up -d --force-recreate ide-door >/dev/null 2>&1 || true
  for p in "${pids[@]}"; do kill -- "-$p" 2>/dev/null || kill "$p" 2>/dev/null || true; done
  # Wait until each group is really gone (vite takes a moment), so the next run finds its ports free; then no mercy.
  for p in "${pids[@]}"; do
    for _ in $(seq 1 50); do kill -0 -- "-$p" 2>/dev/null || kill -0 "$p" 2>/dev/null || break; sleep 0.1; done
    kill -9 -- "-$p" 2>/dev/null || kill -9 "$p" 2>/dev/null || true
  done
  if declare -F superset_redis_stop >/dev/null; then superset_redis_stop "$run/superset"; fi
  [ "${KEEP_RUN:-}" = 1 ] && echo "e2e: run folder kept: $run" || rm -rf "$run"
}
trap stop EXIT
# Nothing here may hold the machine lock for long: the whole run gets 5 minutes (it takes about one), then it stops itself and cleans up.
setsid bash -c 'sleep 420; echo "e2e: gave up after 7 minutes" >&2; kill -TERM "$1"' watchdog $$ &
pids+=($!)
# Waits for an address to answer (curl never waits more than 2 s), for at most $3 seconds, and stops at once if the process $2 dies.
wait_for() {
  local url=$1 pid=$2 limit=$3 log=$4 name=$5 waited=0
  until curl -fs --max-time 2 -o /dev/null "$url"; do
    if ! kill -0 "$pid" 2>/dev/null; then echo "e2e: $name stopped; its log:" >&2; tail -20 "$log" >&2; exit 4; fi
    if [ "$waited" -ge $((limit * 5)) ]; then echo "e2e: $name did not answer at $url in ${limit}s; its log:" >&2; tail -20 "$log" >&2; exit 5; fi
    sleep 0.2; waited=$((waited + 1))
  done
}
start() { setsid "$@" & pids+=($!); }

# The bucket key goes into the vault (RustFS and OpenBao from the dev containers), as the server expects.
mkdir -p "$run/bao" "$run/agent"
printf %s loamz-dev-only >"$run/bao/token"
curl -sf --max-time 5 -o /dev/null -X POST -H "X-Vault-Token: loamz-dev-only" -d '{"data": {"key_id": "loamz-dev", "secret": "loamz-dev-only"}}' http://127.0.0.1:8200/v1/secret/data/loamz-data/bucket \
  || { echo "e2e: OpenBao is not running: docker compose -f deploy/dev/compose.yml up -d" >&2; exit 2; }
curl -s --max-time 5 -o /dev/null -X PUT --aws-sigv4 "aws:amz:us-east-1:s3" --user "loamz-dev:loamz-dev-only" http://127.0.0.1:9000/loamz-data || { echo "e2e: RustFS is not running" >&2; exit 2; }

# The editors' door asks THIS run's server who may come in; editors of an earlier run are removed (they hold that run's address and token).
editors() { docker rm -f $(docker ps -aq --filter label=loamz.ide=1) >/dev/null 2>&1 || true; }
editors
LOAMZ_API_UPSTREAM=host.docker.internal:$api_port docker compose -f deploy/dev/compose.yml up -d --force-recreate ide-door >/dev/null 2>&1 \
  || { echo "e2e: the editor door did not start: docker compose -f deploy/dev/compose.yml up -d ide-door" >&2; exit 2; }
docker image inspect loamz-ide:dev >/dev/null 2>&1 || { echo "e2e: build the editor image first: scripts/build-ide-image.sh" >&2; exit 2; }
# A fake model provider over https for the AI gateway step: MLflow only talks to https providers (trusting this certificate only) and refuses private
# addresses unless told (proposal 0015, spike result).
provider_port=$(free_port)
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=localhost -addext "subjectAltName=DNS:localhost,IP:127.0.0.1" -keyout "$run/provider-key.pem" -out "$run/provider-cert.pem" 2>/dev/null
setsid python3 scripts/fake_provider.py "$provider_port" "$run/provider-cert.pem" "$run/provider-key.pem" >/dev/null 2>&1 &
pids+=($!)
export SSL_CERT_FILE="$run/provider-cert.pem" REQUESTS_CA_BUNDLE="$run/provider-cert.pem" MLFLOW_GATEWAY_API_BASE_ALLOW_PRIVATE_IPS=true LOAMZ_E2E_PROVIDER_PORT=$provider_port LOAMZ_DATA_GATEWAY_SYNC_SECONDS=3
if "$MLFLOW_PY" -c "import flask_wtf" 2>/dev/null; then
  # MLflow with its own roles and workspaces, as in production (proposal 0013); the door's key goes to the vault and to the Data server by reference.
  source scripts/lib-mlflow.sh
  mlflow_native "$run/mlflow" "$mlflow_port" "$MLFLOW_PY"
  pids+=("$MLFLOW_PID")
  curl -sf --max-time 5 -o /dev/null -X POST -H "X-Vault-Token: loamz-dev-only" -d "{\"data\": {\"door_key\": \"$(cat "$run/mlflow/door.key")\", \"kek\": \"$(cat "$run/mlflow/kek")\"}}" http://127.0.0.1:8200/v1/secret/data/loamz-data/mlflow \
    || { echo "e2e: could not store the MLflow door key in OpenBao" >&2; exit 2; }
  export LOAMZ_DATA_MLFLOW_DOOR_KEY_REF=loamz-data/mlflow#door_key LOAMZ_DATA_GATEWAY_KEK_REF=loamz-data/mlflow#kek
else
  MLFLOW_DISABLE_AGENT_HINT=1 start "$MLFLOW_PY" -m mlflow server --host 127.0.0.1 --port "$mlflow_port" --backend-store-uri "sqlite:///$run/mlflow.db" --static-prefix /mlflow-ui --workers 1 >"$run/mlflow.log" 2>&1
fi
# Airflow, for pipelines (proposal 0014), when its venv is there: our access manager, the Dag folder the server writes, its steps asking this server.
# Superset, for dashboards (proposal 0019), when its venv is there: the Data server is its door, connections are `loamz://`.
superset_env=()
if [ -x "$HOME/.cache/loamz/superset-venv-7/bin/superset" ]; then
  source scripts/lib-superset.sh
  superset_port=$(free_port)
  superset_start "$run/superset" "$superset_port"
  pids+=("$SUPERSET_PID")
  curl -sf --max-time 5 -o /dev/null -X POST -H "X-Vault-Token: loamz-dev-only" -d "{\"data\": {\"key\": \"$(cat "$run/superset/key")\"}}" http://127.0.0.1:8200/v1/secret/data/loamz-data/superset \
    || { echo "e2e: could not store the Superset key in OpenBao" >&2; exit 2; }
  superset_env=(LOAMZ_DATA_SUPERSET_URL=http://127.0.0.1:$superset_port LOAMZ_DATA_SUPERSET_DATA_URL=$api LOAMZ_DATA_SUPERSET_KEY_REF=loamz-data/superset#key)
fi
airflow_env=()
if [ -x "$HOME/.cache/loamz/airflow-venv/bin/airflow" ]; then
  source scripts/lib-airflow.sh
  airflow_start "$run/airflow" "$airflow_port" "$api"
  pids+=("$AIRFLOW_PID")
  curl -sf --max-time 5 -o /dev/null -X POST -H "X-Vault-Token: loamz-dev-only" -d "{\"data\": {\"key\": \"$(cat "$run/airflow/key")\", \"step_key\": \"$(cat "$run/airflow/step.key")\"}}" http://127.0.0.1:8200/v1/secret/data/loamz-data/airflow \
    || { echo "e2e: could not store the Airflow keys in OpenBao" >&2; exit 2; }
  airflow_env=(LOAMZ_DATA_AIRFLOW_URL=http://127.0.0.1:$airflow_port LOAMZ_DATA_AIRFLOW_DAGS_DIR="$run/airflow/dags" LOAMZ_DATA_AIRFLOW_KEY_REF=loamz-data/airflow#key LOAMZ_DATA_AIRFLOW_STEP_KEY_REF=loamz-data/airflow#step_key)
fi
env "${airflow_env[@]}" "${superset_env[@]}" LOAMZ_DATA_LISTEN=0.0.0.0:$api_port LOAMZ_DATA_FLIGHT_LISTEN=127.0.0.1:$flight_port LOAMZ_DATA_DATABASE_URL="sqlite:$run/data.db?mode=rwc" \
  LOAMZ_DATA_MLFLOW_URL=http://127.0.0.1:$mlflow_port/mlflow-ui LOAMZ_DATA_BUCKET=loamz-data LOAMZ_DATA_BUCKET_ENDPOINT=http://127.0.0.1:9000 \
  LOAMZ_DATA_BUCKET_STS_ENDPOINT=http://127.0.0.1:9000 LOAMZ_DATA_AGENT_CLIENTS=loamz-agents LOAMZ_DATA_OPENBAO_ADDR=http://127.0.0.1:8200 \
  LOAMZ_DATA_OPENBAO_TOKEN_FILE="$run/bao/token" LOAMZ_DATA_BUCKET_KEY_ID_REF=loamz-data/bucket#key_id LOAMZ_DATA_BUCKET_SECRET_REF=loamz-data/bucket#secret \
  LOAMZ_DATA_DIRECTORY_SECRET_REF=loamz-data/directory#secret LOAMZ_DATA_OIDC_ISSUER=http://127.0.0.1:8082/realms/loamz \
  LOAMZ_DATA_IDE_IMAGE=loamz-ide:dev LOAMZ_DATA_IDE_API_URL=http://host.docker.internal:$api_port \
  LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV=true LOAMZ_DATA_STORAGE_ALLOW_PRIVATE=true LOAMZ_DATA_RATE_LIMIT_PER_MINUTE=100000 LOAMZ_DATA_RATE_LIMIT_BURST=5000 \
  setsid "$BIN/loamz-data" serve >"$run/server.log" 2>&1 &
pids+=($!)
wait_for "$api/readyz" "${pids[-1]}" 60 "$run/server.log" "the server"

timeout 120 python3 scripts/e2e-seed.py "$api" "$run"

cache=${LOAMZ_CACHE:-$HOME/.cache/loamz}
env LOAMZ_DATA_URL="$api" LOAMZ_AGENT_SECRET_FILE="$run/agent.secret" LOAMZ_RUNSC="$cache/runsc" LOAMZ_ROOTFS="$cache/rootfs" LOAMZ_WORK="$run/agent" \
  LOAMZ_PLATFORM="${LOAMZ_PLATFORM:-ptrace}" setsid "$BIN/loamz-runner" agent >"$run/agent.log" 2>&1 &
pids+=($!)
DATA_URL="$api" VITE_OIDC_AUTHORITY=http://127.0.0.1:8082/realms/loamz setsid pnpm --dir web exec vite --host localhost --port 5180 --strictPort >"$run/vite.log" 2>&1 &
pids+=($!)
vite_pid=${pids[-1]}
for _ in $(seq 1 300); do
  grep -q 'Local:.*localhost:5180' "$run/vite.log" && break
  if ! kill -0 "$vite_pid" 2>/dev/null; then echo "e2e: the web app stopped:" >&2; tail -20 "$run/vite.log" >&2; exit 4; fi
  sleep 0.2
done
grep -q 'Local:.*localhost:5180' "$run/vite.log" || { echo "e2e: the web app did not bind port 5180" >&2; exit 5; }
wait_for http://localhost:5180/ "${pids[-1]}" 60 "$run/vite.log" "the web app"
export LOAMZ_E2E_DIR="$run"
timeout 360 node web/e2e/workflow.spec.mjs || { rc=$?; echo "e2e: failed; server log tail:" >&2; tail -15 "$run/server.log" >&2; echo "e2e: agent log tail:" >&2; tail -8 "$run/agent.log" >&2; echo "e2e: superset log tail:" >&2; tail -30 "$run/superset/superset.log" >&2; exit $rc; }
