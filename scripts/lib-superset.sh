#!/usr/bin/env bash
# Starts Superset the way Loamz runs it (proposal 0019): our security manager (deploy/superset) believes only the signed header the Data server's door sets,
# connections are `loamz://` (the SQL driver in sdk/src/loamz/sqlalchemy), under /superset-ui. Sourced by dev.sh and e2e-run.sh.
#   superset_start <folder> <port>      starts it in the background; sets SUPERSET_PID; the door key is <folder>/key
# Needs ~/.cache/loamz/superset-venv-7 (scripts/build-superset.sh; docs/ops/superset.md).
# Launch only this run's Redis. No shared dev container is stopped or reconfigured. It is its own Compose project, so that runs
# never touch each other's; the dev stack names its project (LOAMZ_SUPERSET_PROJECT) so that its Redis is listed with the rest.
superset_redis_start() {
  local dir=$1 project
  mkdir -p "$dir"
  chmod 0700 "$dir"
  (umask 077; python3 -c 'import secrets; print(secrets.token_hex(32))' >"$dir/redis.password")
  printf 'user default on >%s ~* &* +@all\n' "$(cat "$dir/redis.password")" >"$dir/redis.acl"
  chmod 0444 "$dir/redis.acl" # Redis's container user needs it. The parent directory is private.
  project=${LOAMZ_SUPERSET_PROJECT:-loamz-superset-$(python3 -c 'import secrets; print(secrets.token_hex(6))')}
  printf '%s' "$project" >"$dir/redis.project"
  LOAMZ_SUPERSET_REDIS_ACL=$dir/redis.acl docker compose -f deploy/dev/compose.yml -p "$project" --profile superset \
    up -d --no-deps superset-redis || return
  # `up`, not `run`: Docker Desktop lists a `run` container on its own, outside its project.
  LOAMZ_SUPERSET_REDIS_ACL=$dir/redis.acl docker compose -f deploy/dev/compose.yml -p "$project" --profile superset \
    ps -q superset-redis >"$dir/redis.id" || return
  LOAMZ_SUPERSET_REDIS_PORT=$(docker port "$(cat "$dir/redis.id")" 6379/tcp) || return
  LOAMZ_SUPERSET_REDIS_PORT=${LOAMZ_SUPERSET_REDIS_PORT##*:}
  [[ "$LOAMZ_SUPERSET_REDIS_PORT" =~ ^[0-9]+$ ]] || return 1
  export LOAMZ_SUPERSET_REDIS_PORT LOAMZ_SUPERSET_REDIS_PASSWORD_FILE=$dir/redis.password
}

superset_redis_stop() {
  local dir=$1
  if [ -s "$dir/redis.id" ]; then
    docker rm --force --volumes "$(cat "$dir/redis.id")" >/dev/null 2>&1 || true
  fi
  if [ -s "$dir/redis.project" ]; then
    docker network rm "$(cat "$dir/redis.project")_superset-cache" >/dev/null 2>&1 || true
  fi
  rm -f "$dir/redis.id" "$dir/redis.project" "$dir/redis.acl" "$dir/redis.password"
}

superset_start() {
  local dir=$1 port=$2 venv=${LOAMZ_CACHE:-$HOME/.cache/loamz}/superset-venv-7
  superset_redis_start "$dir" || return
  for f in key secret.key; do
    [ -s "$dir/$f" ] || (umask 077; python3 -c 'import secrets; print(secrets.token_hex(32), end="")' >"$dir/$f")
  done
  (
    export PATH=$venv/bin:$PATH PYTHONPATH=$PWD/deploy/superset:$PWD/sdk/src SUPERSET_CONFIG_PATH=$PWD/deploy/superset/superset_config.py
    export SUPERSET_SECRET_KEY SUPERSET_DATABASE_URI=sqlite:///$dir/superset.db LOAMZ_DOOR_KEY_FILE=$dir/key SUPERSET_APP_ROOT=/superset-ui FLASK_APP=superset
    export LOAMZ_SUPERSET_EXTENSIONS=${LOAMZ_CACHE:-$HOME/.cache/loamz}/superset-build/extensions
    SUPERSET_SECRET_KEY=$(cat "$dir/secret.key")
    # Its own tables and roles are made once (and again when its version changes).
    local version cache ready
    version=$("$venv/bin/python" -c 'import importlib.metadata as m; print(m.version("apache-superset"))')
    # `superset init` makes the roles and permissions of what is switched on: again whenever our config or security manager changes.
    local key
    key="$version-$(cat "$PWD/deploy/superset/superset_config.py" "$PWD/deploy/superset/loamz_superset/"*.py | sha256sum | cut -c1-12)"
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
      if ! superset db upgrade >"$dir/upgrade.log" 2>&1; then tail -15 "$dir/upgrade.log" >&2; exit 1; fi
      if ! superset init >"$dir/init.log" 2>&1; then tail -15 "$dir/init.log" >&2; exit 1; fi
      : >"$ready"
      [ $fresh = 0 ] || cp "$dir/superset.db" "$cache"
    fi
    setsid superset run -h 127.0.0.1 -p "$port" --with-threads >"$dir/superset.log" 2>&1 &
    echo $! >"$dir/pid"
  ) || return
  SUPERSET_PID=$(cat "$dir/pid")
}
