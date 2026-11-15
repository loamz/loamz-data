# Pipelines

A pipeline is several steps with dependencies, run by Apache Airflow as you. Where a job runs one file or one statement, a pipeline says "load this
file, then summarise it, then write the report", with retries, a schedule and a history of runs.

Pipelines is in the sidebar under Data engineering, next to Jobs. It opens Airflow's own screens (Dags, runs, task instances, logs) inside the console;
you see only the pipelines you may see.

## A pipeline is a catalog object

It lives in a schema like a table, has an owner, and is granted like one:

| Privilege | Lets you |
|---|---|
| `CREATE_PIPELINE` on the schema | make one |
| `SELECT` | see it, its steps and its runs |
| `EXECUTE` | start it, pause it, clear a task |
| `MODIFY` | change its steps |

Make one from the schema page (**New pipeline**), or with `POST /securables` (`kind: "pipeline"`). Its page has the definition as JSON, an **Open in Airflow**
button and the usual Permissions and Audit tabs.

## The definition

```json
{
  "description": "Orders: load the file, summarise by region, write a report",
  "schedule": "0 2 * * *",
  "steps": [
    {"id": "load_orders", "kind": "import", "file": "nyc.main.uploads/raw/orders.csv", "target": "nyc.main.orders", "mode": "replace"},
    {"id": "by_region", "kind": "sql", "needs": ["load_orders"], "sql": "SELECT region, count(*) FROM nyc.main.orders GROUP BY 1"},
    {"id": "report", "kind": "job", "needs": ["by_region"], "retries": 1, "file": "nyc.main.uploads/pipeline/report.py", "output": "nyc.main.results"}
  ]
}
```

- Three kinds of step: `sql` (a statement), `job` (a Python file in a volume and the volume that keeps what it leaves) and `import` (a file into a table).
- `needs` names the steps that must finish first. At most 50 steps and 200 dependencies; no circles. `retries` is at most 5.
- `schedule` is a cron of five fields, or `null` to run only when asked. A new pipeline starts paused in Airflow; unpause it to let the schedule run.
- It is data, not code. Nothing you type is run by Airflow: each step asks the Data server for what to run.

## Who a step runs as

Every step runs as the pipeline's **owner**, with the owner's rights as they are at that moment, in the same sandboxes as any job. If the owner loses
access to something a step reads, that step fails; it never runs with the rights the owner used to have. Giving a pipeline to someone else (Change owner)
gives them no right to the data its steps read.

## Not here

Airflow's connections, variables, pools, configuration, plugins and providers are not available to anyone, and its API documents are not served. A
pipeline that is dropped takes its Airflow file with it.
