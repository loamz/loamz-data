#!/usr/bin/env bash
# Headless upgrade gate for the installed Superset wheel (see docs/ops/superset.md).
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/lib-superset.sh
venv=${LOAMZ_CACHE:-$HOME/.cache/loamz}/superset-venv-7
[ -x "$venv/bin/superset" ] || { echo "build Superset first: scripts/build-superset.sh" >&2; exit 1; }
dir=$(mktemp -d)
cleanup() {
  if [ -s "$dir/superset.pid" ]; then kill -- "-$(cat "$dir/superset.pid")" 2>/dev/null || true; fi
  superset_redis_stop "$dir"
  rm -rf "$dir"
}
trap cleanup EXIT
port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
superset_redis_start "$dir"
export PATH=$venv/bin:$PATH PYTHONPATH=$PWD/deploy/superset SUPERSET_CONFIG_PATH=$PWD/deploy/superset/superset_config.py
SUPERSET_SECRET_KEY=$(python -c 'import secrets; print(secrets.token_hex(32))')
export SUPERSET_SECRET_KEY SUPERSET_DATABASE_URI=sqlite:///$dir/superset.db
export LOAMZ_DOOR_KEY_FILE=$dir/door.key LOAMZ_SUPERSET_SPIKE=1 LOAMZ_SUPERSET_TOKEN_LOG=$dir/tokens.log SUPERSET_APP_ROOT=/superset FLASK_APP=superset
(umask 077; python -c 'import secrets; print(secrets.token_hex(32))' >"$dir/door.key")
superset db upgrade >"$dir/upgrade.log" 2>&1 || { tail -15 "$dir/upgrade.log"; exit 1; }
superset init >"$dir/init.log" 2>&1 || { tail -15 "$dir/init.log"; exit 1; }
python scripts/superset_bootstrap.py "$dir" >"$dir/bootstrap.log" 2>&1 || { tail -15 "$dir/bootstrap.log"; exit 1; }
setsid superset run -h 127.0.0.1 -p "$port" --with-threads >"$dir/run.log" 2>&1 &
echo $! >"$dir/superset.pid"
ready=false
for _ in $(seq 100); do
  if curl -fsS --max-time 1 -o /dev/null "http://127.0.0.1:$port/superset/health" 2>/dev/null; then ready=true; break; fi
  kill -0 "$(cat "$dir/superset.pid")" 2>/dev/null || break
  sleep .2
done
if ! $ready; then tail -20 "$dir/run.log"; exit 1; fi
python -c 'import importlib.metadata as m; print("Superset", m.version("apache-superset"))'
python scripts/superset_spike.py "$port" "$dir" || { tail -40 "$dir/run.log"; exit 1; }
