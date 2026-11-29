#!/usr/bin/env bash
# Starts Airflow the way Loamz runs it (proposal 0014): our access manager (deploy/airflow) believes only the token the Data server signs, the one
# Dag folder holds the files the server writes, and its steps are all `LoamzStep`, which asks the Data server what to run. Sourced by dev.sh and
# e2e-run.sh.
#   airflow_start <folder> <port> <data server url>   starts the api server, the Dag processor, the scheduler and the triggerer; sets AIRFLOW_PID
# The folder keeps: key (signs people's session), step.key (the operator's), dags/ (what the server writes), and Airflow's own state.
# Needs ~/.cache/loamz/airflow-venv (uv venv --python 3.12; uv pip install apache-airflow==3.4.0 with that release's constraints file).
airflow_start() {
  local dir=$1 port=$2 data_url=$3 venv=${LOAMZ_CACHE:-$HOME/.cache/loamz}/airflow-venv
  mkdir -p "$dir/dags"
  for f in key step.key; do
    [ -s "$dir/$f" ] || head -c 96 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 80 >"$dir/$f"
  done
  (
    export AIRFLOW_HOME=$dir PATH=$venv/bin:$PATH PYTHONPATH=$PWD/deploy/airflow
    export AIRFLOW__CORE__AUTH_MANAGER=loamz_airflow.auth_manager.LoamzAuthManager AIRFLOW__CORE__LOAD_EXAMPLES=False AIRFLOW__CORE__EXECUTOR=LocalExecutor
    export AIRFLOW__CORE__EXECUTION_API_SERVER_URL=http://127.0.0.1:$port/airflow-ui/execution/
    export AIRFLOW__API__HOST=127.0.0.1 AIRFLOW__API__PORT=$port AIRFLOW__API__BASE_URL=http://127.0.0.1:$port/airflow-ui AIRFLOW__API__ENABLE_SWAGGER_UI=False
    export AIRFLOW__API_AUTH__JWT_SECRET
    AIRFLOW__API_AUTH__JWT_SECRET=$(cat "$dir/key")
    export AIRFLOW__DAG_PROCESSOR__DAG_BUNDLE_CONFIG_LIST="[{\"name\":\"loamz\",\"classpath\":\"airflow.dag_processing.bundles.local.LocalDagBundle\",\"kwargs\":{\"path\":\"$dir/dags\",\"refresh_interval\":5}}]"
    export AIRFLOW__DAG_PROCESSOR__DAG_IMPORTER_CONFIGS='[{"classpath":"airflow.sdk.importers.yaml_importer.YamlDagImporter"}]'
    export AIRFLOW__DAG_PROCESSOR__MIN_FILE_PROCESS_INTERVAL=5 AIRFLOW__DAG_PROCESSOR__REFRESH_INTERVAL=5
    export LOAMZ_DATA_URL=$data_url
    export LOAMZ_STEP_KEY
    LOAMZ_STEP_KEY=$(cat "$dir/step.key")
    airflow db migrate >"$dir/migrate.log" 2>&1
    setsid sh -c 'airflow dag-processor & airflow scheduler & airflow triggerer & exec airflow api-server' >"$dir/airflow.log" 2>&1 &
    echo $! >"$dir/pid"
  )
  AIRFLOW_PID=$(cat "$dir/pid")
}
