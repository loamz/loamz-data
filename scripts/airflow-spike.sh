#!/usr/bin/env bash
# Starts Airflow 3.4 in a throwaway folder with two teams and one YAML pipeline each, our auth manager (deploy/airflow), and checks that a person of
# one team sees and runs only their own (proposal 0014). Needs ~/.cache/loamz/airflow-venv: uv venv --python 3.12 and
# uv pip install apache-airflow==3.4.0 with the constraints file of that release.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
S=$(mktemp -d)
API=; DAGS=
trap 'kill $API $DAGS 2>/dev/null || true; sleep 1; kill -9 $API $DAGS 2>/dev/null || true; rm -rf "$S"' EXIT
mkdir -p "$S/dags-a" "$S/dags-b"
export AIRFLOW_HOME=$S PYTHONPATH=$ROOT/deploy/airflow PATH=$HOME/.cache/loamz/airflow-venv/bin:$PATH
export AIRFLOW__CORE__AUTH_MANAGER=loamz_airflow.auth_manager.LoamzAuthManager AIRFLOW__CORE__MULTI_TEAM=True AIRFLOW__CORE__LOAD_EXAMPLES=False
export AIRFLOW__API_AUTH__JWT_SECRET=spike-secret-spike-secret-spike-secret-0123456789-0123456789-0123456789 AIRFLOW__API__PORT=8091
export LOAMZ_AIRFLOW_TEAMS=team-a,team-b
export AIRFLOW__DAG_PROCESSOR__DAG_BUNDLE_CONFIG_LIST="[{\"name\":\"bundle-a\",\"classpath\":\"airflow.dag_processing.bundles.local.LocalDagBundle\",\"kwargs\":{\"path\":\"$S/dags-a\"},\"team_name\":\"team-a\"},{\"name\":\"bundle-b\",\"classpath\":\"airflow.dag_processing.bundles.local.LocalDagBundle\",\"kwargs\":{\"path\":\"$S/dags-b\"},\"team_name\":\"team-b\"}]"
export AIRFLOW__DAG_PROCESSOR__DAG_IMPORTER_CONFIGS='[{"classpath":"airflow.sdk.importers.yaml_importer.YamlDagImporter"}]'
for t in a b; do cat >"$S/dags-$t/orders_$t.yaml" <<YAML
\$schema: https://airflow.apache.org/schemas/dag/2026-10-30.json
dag_id: orders_$t
schedule: null
tasks:
  - id: first
    uses: airflow.providers.standard.operators.empty.EmptyOperator
  - id: second
    uses: airflow.providers.standard.operators.empty.EmptyOperator
    needs: [first]
YAML
done
airflow db migrate >"$S/migrate.log" 2>&1
airflow teams create team-a >/dev/null 2>&1; airflow teams create team-b >/dev/null 2>&1
airflow dag-processor >"$S/dagproc.log" 2>&1 & DAGS=$!
airflow api-server >"$S/api.log" 2>&1 & API=$!
for _ in $(seq 40); do curl -s -o /dev/null http://127.0.0.1:8091/api/v2/monitor/health && break; sleep 1; done
sleep 8
python "$ROOT/scripts/airflow_spike.py" 2>&1 | grep -v HMAC
