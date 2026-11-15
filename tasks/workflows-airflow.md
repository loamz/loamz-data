> **Superseded** by [0014](../docs/proposals/0014-airflow-in-the-console.md): Airflow is built (15 Nov 2026). Do not start this brief.

# Workflows with Airflow, first slice (branch task/workflows)

Proposal docs/proposals/0009-workflows.md and notes/0009-review.md (its amendments are final). Use the Databricks Jobs & Pipelines UI
description in docs/proposals/0009-workflows.md only as a guide for the API shape. Build:
1. The `pipeline` catalog kind and its privileges (CREATE_PIPELINE, EXECUTE); the closed JSON definition schema with the review's limits
   (50 steps, 200 edges, 256 KiB), validated server-side.
2. Record real Airflow 3.1.1 `/api/v2` traffic: `bench/airflow_contract.py` and `docs/design/airflow-contract.md`, as bench/mlflow_contract.py
   does for MLflow (venv ~/.cache/loamz/airflow-venv; create it with uv).
3. The deny-by-default gateway `/api/v1/workspaces/{ws}/airflow/…` with the id map and opaque DAG ids.
4. The shipped DAG factory and the `LoamzStep` operator (submits one step through the Data API as the pipeline owner, narrowed to what the step
   declares, rechecked at every run).
5. Trigger, pause, resume, run history.
6. Durable create, drop and erase across both databases (as 0008's `forget`).
7. Tests on SQLite and Postgres, and a smoke step with a real Airflow. Finish with `scripts/full-check.sh` (the full mode).
