#!/usr/bin/env bash
# Starts Superset the way Loamz runs it (proposal 0019): our security manager (deploy/superset) believes only the signed header the Data server's door sets,
# connections are `loamz://` (the SQL driver in sdk/src/loamz/sqlalchemy), under /superset-ui. Sourced by dev.sh and e2e-run.sh.
#   superset_start <folder> <port>      starts it in the background; sets SUPERSET_PID; the door key is <folder>/key
# Needs ~/.cache/loamz/superset-venv-7 (scripts/build-superset.sh; docs/ops/superset.md).
superset_start() {
  local dir=$1 port=$2 venv=${LOAMZ_CACHE:-$HOME/.cache/loamz}/superset-venv-7
  mkdir -p "$dir"
  for f in key secret.key; do
    [ -s "$dir/$f" ] || head -c 96 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 64 >"$dir/$f"
  done
  (
    export PATH=$venv/bin:$PATH PYTHONPATH=$PWD/deploy/superset SUPERSET_CONFIG_PATH=$PWD/deploy/superset/superset_config.py
    export SUPERSET_SECRET_KEY SUPERSET_DATABASE_URI=sqlite:///$dir/superset.db LOAMZ_DOOR_KEY_FILE=$dir/key SUPERSET_APP_ROOT=/superset-ui FLASK_APP=superset
    export LOAMZ_SUPERSET_EXTENSIONS=${LOAMZ_CACHE:-$HOME/.cache/loamz}/superset-build/extensions
    SUPERSET_SECRET_KEY=$(cat "$dir/secret.key")
    # Its own tables and roles are made once (and again when its version changes).
    local version cache ready
    version=$("$venv/bin/python" -c 'import importlib.metadata as m; print(m.version("apache-superset"))')
    # `superset init` makes the roles and permissions of what is switched on: again whenever our config or security manager changes.
    local key
    key="$version-$(cat "$PWD/deploy/superset/superset_config.py" "$PWD/deploy/superset/loamz_superset/security.py" | sha256sum | cut -c1-12)"
    ready="$dir/ready-$key"
    # Its tables and roles take about a minute to make: a made copy (without anything of ours in it) is kept and copied for every new folder.
    cache=${LOAMZ_CACHE:-$HOME/.cache/loamz}/superset-metadata-$key.db
    if [ ! -f "$ready" ] && [ ! -f "$dir/superset.db" ] && [ -f "$cache" ]; then
      cp "$cache" "$dir/superset.db" && : >"$ready"
    fi
    if [ ! -f "$ready" ]; then
      # Only a database made from nothing is kept as the template: an upgraded one holds this folder's own people and dashboards.
      local fresh=0
      [ -f "$dir/superset.db" ] || fresh=1
      superset db upgrade >"$dir/upgrade.log" 2>&1 && superset init >"$dir/init.log" 2>&1 && : >"$ready" && { [ $fresh = 0 ] || cp "$dir/superset.db" "$cache"; }
    fi
    setsid superset run -h 127.0.0.1 -p "$port" --with-threads >"$dir/superset.log" 2>&1 &
    echo $! >"$dir/pid"
  )
  SUPERSET_PID=$(cat "$dir/pid")
}
