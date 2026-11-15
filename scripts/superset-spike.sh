#!/usr/bin/env bash
# The spike of proposal 0019: Apache Superset behind our security manager (deploy/superset), two workspaces with a database, dataset, chart and dashboard each,
# and two people. Needs ~/.cache/loamz/superset-venv (uv venv --python 3.12; uv pip install apache-superset==6.1.0 "setuptools<81").
set -euo pipefail
cd "$(dirname "$0")/.."
VENV=$HOME/.cache/loamz/superset-venv
D=$(mktemp -d)
trap 'kill $(cat "$D/superset.pid" 2>/dev/null) 2>/dev/null || true; sleep 1; rm -rf "$D"' EXIT
free_port() { python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
port=$(free_port)
head -c 48 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 48 >"$D/door.key"
export PATH=$VENV/bin:$PATH PYTHONPATH=$PWD/deploy/superset SUPERSET_CONFIG_PATH=$PWD/deploy/superset/superset_config.py
export SUPERSET_SECRET_KEY=$(head -c 48 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 48) SUPERSET_DATABASE_URI=sqlite:///$D/superset.db
export LOAMZ_DOOR_KEY_FILE=$D/door.key LOAMZ_SUPERSET_SPIKE=1 LOAMZ_SUPERSET_TOKEN_LOG=$D/tokens.log SUPERSET_APP_ROOT=/superset FLASK_APP=superset
superset db upgrade >"$D/upgrade.log" 2>&1 || { tail -15 "$D/upgrade.log"; exit 1; }
superset init >"$D/init.log" 2>&1 || { tail -15 "$D/init.log"; exit 1; }
python scripts/superset_bootstrap.py "$D" 2>&1 | grep -v Warning | tail -2
setsid superset run -p "$port" --with-threads >"$D/run.log" 2>&1 &
echo $! >"$D/superset.pid"
for _ in $(seq 60); do curl -s -o /dev/null "http://127.0.0.1:$port/superset/health" && break; sleep 1; done
python scripts/superset_spike.py "$port" "$D" || { grep -iE "error adding|Traceback|is_authenticated" -B2 -A6 "$D/run.log" | head -40; exit 1; }
