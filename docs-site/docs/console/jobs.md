# Jobs & Pipelines Console

The Jobs console in Loamz Data provides a Databricks-style "Jobs & Pipelines" interface for tracking automated workloads, inspecting scheduled execution definitions, and reviewing comprehensive run histories.

---

## Overview

The console separates high-level job definitions from flat run execution history via two top-level tabs:
- **Jobs**: A managed directory of recurring job and schedule definitions.
- **Runs**: A chronological history of all scripts and queries executed on the workspace's compute sandboxes.

---

## Jobs View (Definitions)

The primary **Jobs** tab displays configured job definitions and schedules:

| Column | Description |
|---|---|
| **Name** | The name of the job definition, linking directly to its detail screen at `/jobs/<id>`. |
| **Trigger** | Status (`Scheduled` or `Paused - Scheduled`) with cadence translated to plain English (e.g. `Every weekday at 09:00 UTC`, `Every 2 hours UTC`, or `Every 15 minutes`). |
| **Run as** | The identity whose fresh rights and group memberships are evaluated on each firing, displayed using the workspace's Principal component (showing person/service icon and name). |
| **Tags** | Metadata labels assigned to the workload (defaults to `—` when unassigned). |
| **Last 5 runs** | Interactive colored status dots (succeeded, failed, running, cancelled) for the last five runs belonging to this schedule (filtered client-side by `schedule_id`), with duration and timestamp tooltips. |
| **Actions** | An immediate **Run now** action and a contextual menu for pausing, resuming, or deleting the schedule. |

### Immediate Execution ("Run now")

Clicking **Run now** invokes `POST /api/v1/workspaces/{ws}/schedules/{id}/run`, which queues an execution as the schedule's owner with their current permissions, without altering the schedule's regular cadence. If a run for that schedule is already waiting in the queue, the server responds with HTTP 409 Conflict and the console alerts the user with an informative toast notification.

### Filtering

- **Name search**: Real-time filtering matching job and schedule names.
- **Ownership filter**: Segmented toggle to switch between `All` jobs and `Owned by me`.

---

## Job Detail Page (`/jobs/<id>`)

Clicking any job in the list opens its dedicated detail screen, featuring two tabs and a right-hand details rail.

### Runs Tab

The **Runs** tab provides execution history and metrics for the selected job, filtered client-side by `schedule_id`:

1. **Duration History Bar Chart**:
   - A visual timeline displaying the duration of recent runs as vertical bars.
   - Each bar is colored by terminal state:
     - **Green (`succeeded`)**: Normal completion.
     - **Red (`failed` / `timed_out`)**: Process error or timeout limit exceeded.
     - **Blue (`running` / `queued`)**: Active compute execution.
     - **Gray (`cancelled`)**: Stopped before completion.
   - Hovering reveals detailed execution facts (run ID, state, duration, start time), and clicking opens the individual run record.

2. **Paginated Runs Table**:
   - Displays 20 runs per page with `Previous` and `Next` navigation.
   - **Started before** date filter to jump back to historical execution windows.
   - Columns: Start time, Run ID, Launched (`scheduler` or `manual`, populated directly from `r.launched`), Duration, Status badge, and Error message.

3. **Right Rail**:
   - **Job details**: Unique schedule ID with copy shortcut, Run as owner (rendered with `<Principal />`), and description (`—` when unset).
   - **Schedules & triggers**: Plain-English cadence (e.g. `Every day at 00:00 UTC`), current state badge (`active` or `paused`), next scheduled run time, and inline Pause/Resume/Delete actions.
   - **Tags**: Workload tags (`—` when unset).

### Tasks Tab

The **Tasks** tab renders the exact task definition returned by `GET /schedules`:
- **Python jobs** (`kind: "job"`): The executable script.
- **SQL queries** (`kind: "sql"`): The query statement.
- **Table maintenance** (`kind: "maintenance"`): Automated compaction and snapshot expiration summary.

### Importing shared code (`python_path`)

A job, or a schedule's job definition, can name folders of volumes to import from, so a script can use a shared package:

```json
{"file": {"volume": "<code volume>", "path": "etl/daily.py"},
 "python_path": [{"volume": "<code volume>", "path": "common"}],
 "output": "<results volume>"}
```

- Each folder goes on `PYTHONPATH` in the sandbox, in the order given, so `common/clean.py` is imported as `import clean` when the folder is `common`, and as `from common.clean import tidy` when the folder is the volume's root (an empty `path`).
- Needs READ on every volume. A volume the person cannot read is "not found", as for any input. At most 8 folders, with no `..` and no empty parts.
- Only the files under the named folders are fetched before the script starts (at most 200). A volume that is also an input is already there whole.
- The run's `spec.python_path` lists each folder as `{id, name, path, mounted}`.

### Secrets for jobs (`secrets`)

A pipeline that needs a database password or an API key asks for it by name, so the code never holds it:

```json
{"file": {"volume": "<code volume>", "path": "etl/daily.py"}, "secrets": ["pg_password"], "output": "<results volume>"}
```

- A workspace admin saves the secret in **Settings, Secrets for jobs** (`PUT /api/v1/workspaces/{ws}/run-secrets/{name}`, in their own session, never from an editor). It is write-only: kept in the vault, never shown again. Names are lower-case words, digits and underscores.
- In the job, `loamz.secret("pg_password")` is the value (it is the environment variable `LOAMZ_SECRET_PG_PASSWORD`). From the CLI: `loamz run file.py --secret pg_password`; `loamz secrets` lists the names.
- A name that does not exist is refused when the job is submitted. The run's record holds only the name; the value is read from the vault when the run starts, and the machine replaces it with `***` in the output it reports.
- Anyone who can run jobs in the workspace can name a secret (its code could print it to somewhere else, so give jobs only what the workspace's runners may use). At most 8 per job.

---

## Flat Runs History & Run Page (`/runs/<id>`)

The second top-level tab on `/jobs` retains the flat list of all recent executions across the workspace. Every run displays who triggered it via the Principal identity component (`By`).

On the individual Run detail page (`/runs/<id>`):
- **Server import summaries**: For jobs created by the server to import files (identified by scripts starting with `# Brings one file in`), the console presents a clean summary card detailing what was imported, the source file path or URL, the destination table, and the total rows committed. The underlying Python script is tucked cleanly behind a "Show script" toggle.
- **Person-authored jobs**: User-submitted scripts continue to be displayed directly in full.
- **Schedule breadcrumbs**: When a run was fired by a schedule (`schedule_id` present), its top breadcrumb links directly to the parent job definition at `/jobs/<schedule_id>`.

---

## Ingest Wizard

Alongside "New job", the Jobs screen features an **Ingest data** action for taking external files and volume data into Iceberg tables without writing boilerplate ETL code:

- **Sources**: Select files or directories from a managed volume (`volume` source) or point to a public web dataset (`https://...` URL source).
- **Target Table**: Specify destination table in standard 3-part `catalog.schema.table` notation.
- **Ingestion Mode**:
  - `create`: Materializes a fresh table from source schema.
  - `append`: Loads additional rows into an existing table.
  - `replace`: Overwrites target table data cleanly.
- **Execution Options**:
  - **Run now**: Triggers immediate import via `POST /workspaces/{ws}/imports`.
  - **Keep ingesting**: Establishes a recurring ingest schedule (`POST /workspaces/{ws}/schedules` with `definition.kind: "ingest"`). The scheduler watches the volume folder, ingesting newly added files incrementally (the first file initializes the table schema, and subsequent files append). Ingest jobs appear in the Jobs directory marked with their source folder and target table.
