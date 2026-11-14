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
# The Workspace editor keeps its files and settings in .dev/ide/work; seed settings once (no trust prompt, no welcome page, no AI chat).
ide=.dev/ide/work/.openvscode-server/data
for kind in Machine User; do
  if [ ! -f "$ide/$kind/settings.json" ]; then
    mkdir -p "$ide/$kind"
    printf '{"security.workspace.trust.enabled": false, "workbench.startupEditor": "none", "chat.disableAIFeatures": true, "workbench.secondarySideBar.defaultVisibility": "hidden", "window.autoDetectColorScheme": true, "telemetry.telemetryLevel": "off", "git.openRepositoryInParentFolders": "never"}\n' >"$ide/$kind/settings.json"
  fi
done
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
export LOAMZ_DATA_LISTEN=127.0.0.1:8020 LOAMZ_DATA_DATABASE_URL="sqlite:$PWD/.dev/data.db?mode=rwc" LOAMZ_DATA_BUCKET=$bucket LOAMZ_DATA_BUCKET_ENDPOINT=$s3 LOAMZ_DATA_BUCKET_STS_ENDPOINT=$s3 LOAMZ_DATA_AGENT_CLIENTS=loamz-agents
export LOAMZ_DATA_OPENBAO_ADDR=$bao LOAMZ_DATA_OPENBAO_TOKEN_FILE=$PWD/.dev/openbao-token LOAMZ_DATA_BUCKET_KEY_ID_REF=loamz-data/bucket#key_id LOAMZ_DATA_BUCKET_SECRET_REF=loamz-data/bucket#secret LOAMZ_DATA_DIRECTORY_SECRET_REF=loamz-data/directory#secret
export LOAMZ_DATA_OIDC_ISSUER=http://127.0.0.1:8082/realms/loamz
export LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV=true LOAMZ_DATA_STORAGE_ALLOW_PRIVATE=true LOAMZ_DATA_RATE_LIMIT_PER_MINUTE=100000 LOAMZ_DATA_RATE_LIMIT_BURST=5000
export VITE_OIDC_AUTHORITY=http://127.0.0.1:8082/realms/loamz VITE_IDE_URL="http://127.0.0.1:3100/?folder=/home/workspace"
# Debug binaries by default (the ones the tests build; no slow optimized build). LOAMZ_BIN_DIR=target/release runs the release ones.
BIN=${LOAMZ_BIN_DIR:-target/debug}
[ -x "$BIN/loamz-data" ] && [ -x "$BIN/loamz-runner" ] || cargo build -p loamz-data-server -p loamz-runner
mlpid=""
trap '[ -n "$mlpid" ] && kill -- -"$mlpid" 2>/dev/null; kill 0' EXIT
# The first migration is edited in place while nothing is committed (no backward compatibility), so a database made by an older checkout is
# refused. When the migration changed, the old development database is set aside (kept, never deleted) and a fresh one is made.
want=$(cat server/server/migrations/*.sql | sha256sum | cut -c1-16)
if [ -f .dev/data.db ] && [ "$(cat .dev/migrations.sha 2>/dev/null)" != "$want" ]; then
  mv .dev/data.db ".dev/data.db.old-$(date +%Y%m%d-%H%M%S)"; rm -f .dev/data.db-shm .dev/data.db-wal .dev/agent.secret
  echo "dev: the database schema changed; the old development database was set aside as .dev/data.db.old-*, a new one starts empty" >&2
fi
printf %s "$want" >.dev/migrations.sha
# MLflow, behind the gateway, as in production (its own server on this computer only). Without it the console's MLflow screens say it is not set up.
MLFLOW_PY=${LOAMZ_CACHE:-$HOME/.cache/loamz}/mlflow-venv/bin/python
if [ -x "$MLFLOW_PY" ]; then
  MLFLOW_DISABLE_AGENT_HINT=1 setsid "$MLFLOW_PY" -m mlflow server --host 127.0.0.1 --port 5100 --backend-store-uri "sqlite:///$PWD/.dev/mlflow.db" --workers 1 >.dev/mlflow.log 2>&1 &
  mlpid=$!
  export LOAMZ_DATA_MLFLOW_URL=http://127.0.0.1:5100
else
  echo "dev: no MLflow (the venv ~/.cache/loamz/mlflow-venv is missing); the MLflow screens will say it is not set up" >&2
fi
"$BIN/loamz-data" serve &
if [ -x "$BIN/loamz-runner" ] && [ -f .dev/agent.secret ]; then
  CACHE=${LOAMZ_CACHE:-$HOME/.cache/loamz}
  LOAMZ_DATA_URL="http://127.0.0.1:8020" LOAMZ_AGENT_SECRET_FILE="$PWD/.dev/agent.secret" \
    LOAMZ_RUNSC="${CACHE}/runsc" LOAMZ_ROOTFS="${CACHE}/rootfs" LOAMZ_WORK="$(mktemp -d)" \
    LOAMZ_PLATFORM="${LOAMZ_PLATFORM:-ptrace}" "$BIN/loamz-runner" agent &
fi
(cd web && [ -d node_modules ] || pnpm install)
(cd web && pnpm exec vite --host localhost --port 5180 --strictPort) &
wait
