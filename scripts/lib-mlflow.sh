#!/usr/bin/env bash
# Starts MLflow the way Loamz runs it (proposal 0013): its own roles and workspaces on, nothing allowed unless the Data server wrote a role for
# it, and the one identity it believes the signed header from the Data server (deploy/mlflow/loamz_auth.py). Sourced by dev.sh and e2e-run.sh.
#   mlflow_native <folder> <port> <python>      starts it in the background; sets MLFLOW_PID; the door key is <folder>/door.key and the passphrase that encrypts
#                                              the AI gateway's provider keys is <folder>/kek (in production from OpenBao)
# Needs `mlflow[auth]` in that Python (flask_wtf).
mlflow_native() {
  local dir=$1 port=$2 py=$3
  mkdir -p "$dir"
  for f in door.key admin.pass flask.key kek; do
    [ -s "$dir/$f" ] || head -c 48 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 48 >"$dir/$f"
  done
  sed "s#sqlite:///basic_auth.db#sqlite:///$dir/auth.db#" deploy/mlflow/auth.ini >"$dir/auth.ini"
  # No job runner: MLflow's own jobs (online scoring, run-a-scorer, prompt optimisation) would run on this server, outside our identity, budgets and
  # sandbox.
  MLFLOW_SERVER_ENABLE_JOB_EXECUTION=false MLFLOW_DISABLE_AGENT_HINT=1 PYTHONPATH="$PWD/deploy/mlflow" MLFLOW_AUTH_CONFIG_PATH="$dir/auth.ini" MLFLOW_AUTH_ADMIN_PASSWORD="$(cat "$dir/admin.pass")" \
    MLFLOW_FLASK_SERVER_SECRET_KEY="$(cat "$dir/flask.key")" LOAMZ_DOOR_KEY_FILE="$dir/door.key" MLFLOW_CRYPTO_KEK_PASSPHRASE="$(cat "$dir/kek")" \
    setsid "$py" -m mlflow server --host 127.0.0.1 --port "$port" --app-name basic-auth --enable-workspaces \
      --backend-store-uri "sqlite:///$dir/mlflow.db" --artifacts-destination "$dir/artifacts" --serve-artifacts --static-prefix /mlflow-ui --workers 1 >"$dir/mlflow.log" 2>&1 &
  MLFLOW_PID=$!
}
