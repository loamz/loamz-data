#!/usr/bin/env bash
# Starts a server of its own (a fresh database in a per-run folder, a free port) with its own MLflow, as e2e-run.sh does and with MLflow's roles
# and workspaces on (proposal 0013), then runs scripts/mlflow-model-smoke.py against it and always stops what it started.
# It touches nothing of the dev stack's: not its ports, and its secrets go to the vault under loamz-data/smoke/ (not loamz-data/mlflow).
#   scripts/mlflow-model-smoke.sh
# When gVisor and the serving image are there (scripts/fetch-runsc.sh; server/runner/rootfs/build.sh --serving) a real runner also serves the model.
# Needs the dev containers up (docker compose -f deploy/dev/compose.yml up -d) and `python3 deploy/dev/seed.py` run once on this computer.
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
"$MLFLOW_PY" -c "import flask_wtf, sklearn" 2>/dev/null || { echo "smoke: $MLFLOW_PY needs mlflow[auth] and scikit-learn" >&2; exit 2; }

free_port() { python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
run=$(mktemp -d "${TMPDIR:-/tmp}/loamz-model-smoke-XXXXXX")
api_port=$(free_port); flight_port=$(free_port); mlflow_port=$(free_port)
api=http://127.0.0.1:$api_port
BIN=${LOAMZ_BIN_DIR:-${CARGO_TARGET_DIR:-target}/debug}
# This tree's program (a build is incremental), copied at once: worktrees share one target folder, and a build in another would replace it.
cache=${LOAMZ_CACHE:-$HOME/.cache/loamz}
serving=${LOAMZ_SERVING_ROOTFS:-$cache/rootfs-serving}
packages=(-p loamz-data-server)
[ -x "$cache/runsc" ] && [ -x "$serving/usr/local/bin/mlflow" ] && packages+=(-p loamz-runner)
cargo build "${packages[@]}"
cp "$BIN/loamz-data" "$run/loamz-data"
grep -aq 'serving\.model\.read' "$run/loamz-data" || { echo "smoke: $BIN/loamz-data was built from another tree (a shared target folder): build this one, then run again" >&2; exit 2; }

pids=()
stop() {
  for p in "${pids[@]}"; do kill -- "-$p" 2>/dev/null || kill "$p" 2>/dev/null || true; done
  for p in "${pids[@]}"; do
    for _ in $(seq 1 50); do kill -0 -- "-$p" 2>/dev/null || kill -0 "$p" 2>/dev/null || break; sleep 0.1; done
    kill -9 -- "-$p" 2>/dev/null || kill -9 "$p" 2>/dev/null || true
  done
  [ "${KEEP_RUN:-}" = 1 ] && echo "smoke: run folder kept: $run" || rm -rf "$run"
}
trap stop EXIT
wait_for() {
  local url=$1 pid=$2 limit=$3 log=$4 name=$5 waited=0
  until curl -fs --max-time 2 -o /dev/null "$url"; do
    if ! kill -0 "$pid" 2>/dev/null; then echo "smoke: $name stopped; its log:" >&2; tail -20 "$log" >&2; exit 4; fi
    if [ "$waited" -ge $((limit * 5)) ]; then echo "smoke: $name did not answer at $url in ${limit}s; its log:" >&2; tail -20 "$log" >&2; exit 5; fi
    sleep 0.2; waited=$((waited + 1))
  done
}

vault() { curl -sf --max-time 5 -o /dev/null -X POST -H "X-Vault-Token: loamz-dev-only" -d "$2" "http://127.0.0.1:8200/v1/secret/data/loamz-data/smoke/$1" || { echo "smoke: OpenBao is not running: docker compose -f deploy/dev/compose.yml up -d" >&2; exit 2; }; }
mkdir -p "$run/bao"
printf %s loamz-dev-only >"$run/bao/token"
vault bucket '{"data": {"key_id": "loamz-dev", "secret": "loamz-dev-only"}}'
curl -s --max-time 5 -o /dev/null -X PUT --aws-sigv4 "aws:amz:us-east-1:s3" --user "loamz-dev:loamz-dev-only" http://127.0.0.1:9000/loamz-data || { echo "smoke: RustFS is not running" >&2; exit 2; }

source scripts/lib-mlflow.sh
# MLflow as the deploy runs it, with one change: its files are proxied (`mlflow-artifacts:/`), so a client's uploads and reads go through the gateway at
# the tracking address. lib-mlflow.sh's `--default-artifact-root <folder>` makes a client on the same computer write into that folder itself.
eval "$(declare -f mlflow_native | sed 's#--default-artifact-root "$dir/artifacts"#--artifacts-destination "$dir/artifacts" --serve-artifacts#')"
mlflow_native "$run/mlflow" "$mlflow_port" "$MLFLOW_PY"
pids+=("$MLFLOW_PID")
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

# HOLD=<seconds>: leave the server up for that long and print its address, to try things by hand against it.
if [ -n "${HOLD:-}" ]; then echo "smoke: server at $api for ${HOLD}s"; sleep "$HOLD"; exit 0; fi
if [ "${#packages[@]}" -gt 2 ]; then
  cp "$BIN/loamz-runner" "$run/loamz-runner"
  export LOAMZ_SMOKE_RUNNER="$run/loamz-runner" LOAMZ_RUNSC="$cache/runsc" LOAMZ_ROOTFS="$cache/rootfs" LOAMZ_SERVING_ROOTFS="$serving" LOAMZ_WORK="$run/agent"
fi
timeout 400 "$MLFLOW_PY" scripts/mlflow-model-smoke.py "$api"
