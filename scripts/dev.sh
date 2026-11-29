#!/usr/bin/env bash
# Runs Loamz Data on this computer against the local Keycloak and RustFS: the server, then the web app at http://localhost:5180.
# Needs the dev stack (docker compose -f deploy/dev/compose.yml up -d: Keycloak, Postgres, RustFS, OpenBao).
# Sign in with a person from .dev/accounts.json (made by deploy/dev/seed.py): ana is the account admin of the organization acme.
# Data bytes live in RustFS (the bucket loamz-data, made here if missing); the database is in .dev/ (not committed). Stop with Ctrl-C.
# Another S3-compatible store is only different settings: LOAMZ_DATA_BUCKET_* (see CLAUDE.md), nothing else changes.
set -euo pipefail
cd "$(dirname "$0")/.."
s3=http://127.0.0.1:9000 bao=http://127.0.0.1:8200 key=loamz-dev secret=loamz-dev-only bucket=loamz-data
down() { echo "$1 is not running: docker compose -f deploy/dev/compose.yml up -d" >&2; exit 1; }
# Idempotent: an existing bucket answers 409.
curl -s -o /dev/null -X PUT --aws-sigv4 "aws:amz:us-east-1:s3" --user "$key:$secret" "$s3/$bucket" || down RustFS
# Every secret lives in OpenBao (dev mode, root token loamz-dev-only). The server's login to it is the one file.
mkdir -p .dev
printf %s loamz-dev-only >.dev/openbao-token
put() { curl -sf -o /dev/null -X POST -H "X-Vault-Token: loamz-dev-only" -d "{\"data\": $2}" "$bao/v1/secret/data/$1" || down OpenBao; }
put loamz-data/bucket "{\"key_id\": \"$key\", \"secret\": \"$secret\"}"
# The secret of the Keycloak client the server creates organizations and people through (set in deploy/dev/compose.yml).
put loamz-data/directory '{"secret": "directory-dev-only"}'
# People sign in to OpenBao with Keycloak (dev mode forgets its settings when it restarts, so this runs every time).
deploy/dev/openbao_sso.py
# Loamz Agents' own client, so token exchange (an agent acting for a person) works here as it does in production. Idempotent.
deploy/dev/agents_client.py >/dev/null
# Editors in containers reach this server through the host gateway, so it listens on every address (development only).
export LOAMZ_DATA_LISTEN=0.0.0.0:8020 LOAMZ_DATA_DATABASE_URL="sqlite:$PWD/.dev/data.db?mode=rwc" LOAMZ_DATA_BUCKET=$bucket LOAMZ_DATA_BUCKET_ENDPOINT=$s3 LOAMZ_DATA_BUCKET_STS_ENDPOINT=$s3 LOAMZ_DATA_AGENT_CLIENTS=loamz-agents
export LOAMZ_DATA_OPENBAO_ADDR=$bao LOAMZ_DATA_OPENBAO_TOKEN_FILE=$PWD/.dev/openbao-token LOAMZ_DATA_BUCKET_KEY_ID_REF=loamz-data/bucket#key_id LOAMZ_DATA_BUCKET_SECRET_REF=loamz-data/bucket#secret LOAMZ_DATA_DIRECTORY_SECRET_REF=loamz-data/directory#secret
export LOAMZ_DATA_OIDC_ISSUER=http://127.0.0.1:8082/realms/loamz
export LOAMZ_DATA_IDE_IMAGE=loamz-ide:dev LOAMZ_DATA_IDE_API_URL=http://host.docker.internal:8020 LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV=true LOAMZ_DATA_STORAGE_ALLOW_PRIVATE=true LOAMZ_DATA_RATE_LIMIT_PER_MINUTE=100000 LOAMZ_DATA_RATE_LIMIT_BURST=5000
export VITE_OIDC_AUTHORITY=http://127.0.0.1:8082/realms/loamz
# Debug binaries by default (the ones the tests build; no slow optimized build). LOAMZ_BIN_DIR=target/release runs the release ones.
BIN=${LOAMZ_BIN_DIR:-target/debug}
[ -x "$BIN/loamz-data" ] && [ -x "$BIN/loamz-runner" ] || cargo build -p loamz-data-server -p loamz-runner
mlpid=""
afpid=""
sspid=""
trap '[ -n "$mlpid" ] && kill -- -"$mlpid" 2>/dev/null; [ -n "$afpid" ] && kill -- -"$afpid" 2>/dev/null; [ -n "$sspid" ] && kill -- -"$sspid" 2>/dev/null; if declare -F superset_redis_stop >/dev/null; then superset_redis_stop "$PWD/.dev/superset"; fi; kill 0' EXIT
# The first migration is edited in place while nothing is committed (no backward compatibility), so a database made by an older checkout is
# refused. When a migration it has already applied changed or is gone, the old development database is set aside (kept, never deleted) and a
# fresh one is made. A new migration is not a reason: the server applies it to the database it has.
if [ -f .dev/data.db ] && ! python3 - <<'PY'
import glob, hashlib, os, re, sqlite3, sys
files = {int(re.match(r"(\d+)_", os.path.basename(f)).group(1)): f for f in glob.glob("server/server/migrations/*.sql")}
try:
    applied = sqlite3.connect(".dev/data.db").execute("SELECT version, hex(checksum) FROM _sqlx_migrations").fetchall()
except sqlite3.Error:
    sys.exit(1)
sys.exit(0 if all(v in files and hashlib.sha384(open(files[v], "rb").read()).hexdigest().upper() == c for v, c in applied) else 1)
PY
then
  mv .dev/data.db ".dev/data.db.old-$(date +%Y%m%d-%H%M%S)"; rm -f .dev/data.db-shm .dev/data.db-wal .dev/agent.secret
  # The pipelines of the old database are gone; so are their files, and Airflow's memory of them.
  rm -rf .dev/airflow/dags .dev/airflow/airflow.db
  echo "dev: a migration the database already applied changed; the old development database was set aside as .dev/data.db.old-*, a new one starts empty" >&2
fi
# MLflow, behind the gateway, as in production (its own server on this computer only). Without it the console's MLflow screens say it is not set up.
MLFLOW_PY=${LOAMZ_CACHE:-$HOME/.cache/loamz}/mlflow-venv/bin/python
if [ -x "$MLFLOW_PY" ]; then
  # With `mlflow[auth]` installed MLflow runs with its own roles and workspaces (proposal 0013); without it, as before. A switch of mode starts
  # both databases afresh (what one mode made, the other cannot read): the old ones are set aside, never deleted.
  mode=plain
  if [ "${LOAMZ_MLFLOW_NATIVE:-1}" != 0 ] && "$MLFLOW_PY" -c "import flask_wtf" 2>/dev/null; then mode=native; fi
  if [ -f .dev/data.db ] && [ "$(cat .dev/mlflow.mode 2>/dev/null || echo plain)" != "$mode" ]; then
    stamp=$(date +%Y%m%d-%H%M%S)
    mv .dev/data.db ".dev/data.db.old-$stamp"; rm -f .dev/data.db-shm .dev/data.db-wal .dev/agent.secret
    [ -f .dev/mlflow.db ] && mv .dev/mlflow.db ".dev/mlflow.db.old-$stamp"
    echo "dev: MLflow's mode is now $mode; the old development databases were set aside as .dev/*.old-$stamp, new ones start empty" >&2
  fi
  printf %s "$mode" >.dev/mlflow.mode
  if [ "$mode" = native ]; then
    source scripts/lib-mlflow.sh
    mlflow_native "$PWD/.dev/mlflow-native" 5100 "$MLFLOW_PY"
    mlpid=$MLFLOW_PID
    put loamz-data/mlflow "{\"door_key\": \"$(cat .dev/mlflow-native/door.key)\", \"kek\": \"$(cat .dev/mlflow-native/kek)\"}"
    export LOAMZ_DATA_MLFLOW_DOOR_KEY_REF=loamz-data/mlflow#door_key LOAMZ_DATA_GATEWAY_KEK_REF=loamz-data/mlflow#kek
  else
    MLFLOW_DISABLE_AGENT_HINT=1 setsid "$MLFLOW_PY" -m mlflow server --host 127.0.0.1 --port 5100 --backend-store-uri "sqlite:///$PWD/.dev/mlflow.db" --static-prefix /mlflow-ui --workers 1 >.dev/mlflow.log 2>&1 &
    mlpid=$!
  fi
  # Under /mlflow-ui because MLflow serves its screens and its API below one prefix; the gateway and the framed screens both use it.
  export LOAMZ_DATA_MLFLOW_URL=http://127.0.0.1:5100/mlflow-ui
else
  echo "dev: no MLflow (the venv ~/.cache/loamz/mlflow-venv is missing); the MLflow screens will say it is not set up" >&2
fi
# Airflow, for pipelines (proposal 0014): its own server on this computer only, our access manager in front of every question, the Data server
# writing its files. Without the venv the console says pipelines are not set up.
AIRFLOW_VENV=${LOAMZ_CACHE:-$HOME/.cache/loamz}/airflow-venv
if [ -x "$AIRFLOW_VENV/bin/airflow" ]; then
  source scripts/lib-airflow.sh
  airflow_start "$PWD/.dev/airflow" 8095 http://127.0.0.1:8020
  afpid=$AIRFLOW_PID
  put loamz-data/airflow "{\"key\": \"$(cat .dev/airflow/key)\", \"step_key\": \"$(cat .dev/airflow/step.key)\"}"
  export LOAMZ_DATA_AIRFLOW_URL=http://127.0.0.1:8095 LOAMZ_DATA_AIRFLOW_DAGS_DIR=$PWD/.dev/airflow/dags LOAMZ_DATA_AIRFLOW_KEY_REF=loamz-data/airflow#key LOAMZ_DATA_AIRFLOW_STEP_KEY_REF=loamz-data/airflow#step_key
else
  echo "dev: no Airflow (the venv ~/.cache/loamz/airflow-venv is missing); pipelines will say they are not set up" >&2
fi
# Superset, for dashboards (proposal 0019): its own server on this computer only, our security manager, the Data server as its door. Without the venv the
# console says dashboards are not set up.
SUPERSET_VENV=${LOAMZ_CACHE:-$HOME/.cache/loamz}/superset-venv-7
if [ -x "$SUPERSET_VENV/bin/superset" ]; then
  source scripts/lib-superset.sh
  export LOAMZ_SUPERSET_PROJECT=loamz-data-dev
  superset_start "$PWD/.dev/superset" 8097
  sspid=$SUPERSET_PID
  put loamz-data/superset "{\"key\": \"$(cat .dev/superset/key)\"}"
  export LOAMZ_DATA_SUPERSET_URL=http://127.0.0.1:8097 LOAMZ_DATA_SUPERSET_DATA_URL=http://127.0.0.1:8020 LOAMZ_DATA_SUPERSET_KEY_REF=loamz-data/superset#key
else
  echo "dev: no Superset (the venv ~/.cache/loamz/superset-venv-7 is missing: scripts/build-superset.sh); dashboards will say they are not set up" >&2
fi
"$BIN/loamz-data" serve &
if [ -x "$BIN/loamz-runner" ] && [ -f .dev/agent.secret ]; then
  CACHE=${LOAMZ_CACHE:-$HOME/.cache/loamz}
  LOAMZ_DATA_URL="http://127.0.0.1:8020" LOAMZ_AGENT_SECRET_FILE="$PWD/.dev/agent.secret" \
    LOAMZ_RUNSC="${CACHE}/runsc" LOAMZ_ROOTFS="${CACHE}/rootfs" LOAMZ_WORK="$(mktemp -d)" \
    LOAMZ_PLATFORM="${LOAMZ_PLATFORM:-ptrace}" "$BIN/loamz-runner" agent &
fi
(cd web && [ -d node_modules ] || pnpm install)
# The Agents page reaches a Loamz Agents server on this origin at /agents (vite proxies it to AGENTS_URL, default 127.0.0.1:8000); without one it says so.
# Only when one answers: a closed port on this computer can hang instead of refusing, and the page would wait on it.
agents_url=${VITE_AGENTS_URL:-}
[ -z "$agents_url" ] && curl -s --max-time 2 -o /dev/null "${AGENTS_URL:-http://127.0.0.1:8000}/health" 2>/dev/null && agents_url=/agents
(cd web && VITE_AGENTS_URL=$agents_url pnpm exec vite --host localhost --port 5180 --strictPort) &
wait
