# Pipelines

A pipeline is several steps with dependencies, run by Apache Airflow as you. Where a job runs one file or one statement, a pipeline says "load this
file, then summarise it, then write the report", with retries, a schedule and a history of runs.

Pipelines is in the sidebar under Data engineering, next to Jobs. It opens our own pipelines screens: a list, and a page per pipeline with run history, an interactive step graph, the definition and permissions; Airflow's framed UI stays one click away under **Open in Airflow**.

## Pipelines list

The list shows every pipeline you may see in the workspace:
- **Name and catalog path:** e.g. `nyc.main.daily_orders`.
- **Description:** what the pipeline does.
- **Last 5 runs:** chronological status dots with duration and timestamp tooltips.
- **Schedule:** plain English cadence (e.g. `Every day at 02:00 UTC`), with an indicator when paused.
- **Owner:** the Principal who owns the pipeline and whose permissions are checked at each step.
- **Next run:** estimated next execution time, or `—` if paused or manual.
- **Actions:** trigger an immediate run (**Run now**), or **Pause** / **Resume** the schedule without opening the pipeline page.
- **Filter and search:** filter by name, path or description, and filter by state (`Active` or `Paused`).

## Pipeline page

Opening a pipeline reveals:
- **Header:** pipeline name, state badge (`Active` or `Paused`), **Run now**, **Pause** / **Resume**, and a **More** menu to **Open in Airflow**, **Change owner**, or **Drop**.
- **Runs tab:** a duration bar chart showing the last 30 runs, followed by a detailed run history table with state, trigger (manual, schedule, API), start time, and duration. Expanding a run reveals each step's execution state, retry count, and a direct link to the underlying Loamz run (`/runs/<id>`). You can also cancel an in-flight run or retry a failed step directly from this tab.
- **Graph tab:** renders the pipeline's steps arranged from left to right by dependency depth. Nodes are color-coded by their execution status in the latest run. Clicking a step opens details showing its inputs, parameters (SQL statement, script path, or import target), dependencies, and Loamz run link.
- **Definition tab:** the JSON definition editor. Users with `MODIFY` privilege can edit and save the definition; for others it is read-only.
- **Permissions tab:** manages catalog access control (readers, contributors, owners) with Unity Catalog privileges.
- **Audit tab:** displays the full governance audit trail of who created, edited, paused, resumed, or triggered the pipeline.

## Open in Airflow

While day-to-day management occurs in our own console pages, clicking **Open in Airflow** loads Airflow's native UI in a framed view (`/pipelines-airflow/dags/...`) on its own origin with an isolated ticket-based session. Airflow's administrative routes remain strictly denied.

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

- `sql` runs a statement, `check` checks its result, `job` runs a Python file, and `import` loads one file. `ingest` reads an external connection.
- `ingest_files` takes up new CSV or Parquet files by `volume`, `folder` and `format` into `target` (`catalog.schema.table`). It takes one file by default, or up to ten with `max_files`. The files of one run land together or not at all: the first batch creates a missing table, later ones append. Claims are separate for each pipeline step. A file whose run failed, was cancelled or timed out is taken again by the next try, so a file that cannot be read keeps failing the step until it is fixed or removed.
- `maintenance` names a `table` and an `action` (`compact` or `expire`). The optional `older_than` value for expiry is in seconds.
- `job` writes to an `output` volume or to `table_writes`, reads `inputs` (tables and volumes as `catalog.schema.name`) and takes `timeout_s` (up to 3600, the default). It can name `secrets` and `connections`. Its optional JSON `arguments` are available to the script in `/workspace/args.json`.
- Use `notify` to send email or a webhook when a pipeline run fails.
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
