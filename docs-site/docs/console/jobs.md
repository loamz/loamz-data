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
| **Name** | The name of the job definition, linking directly to `/jobs/<id>`. |
| **Trigger** | Status (`Scheduled` or `Paused - Scheduled`) with cadence translated to plain English (e.g. `Every weekday at 09:00 UTC`, `Every 2 hours UTC`, or `Every 15 minutes`). |
| **Run as** | The identity whose fresh rights and group memberships are evaluated on each firing. |
| **Tags** | Metadata labels assigned to the workload. |
| **Last 5 runs** | Interactive colored status dots (succeeded, failed, running, cancelled) for the last five runs, with duration and timestamp tooltips. |
| **Actions** | An immediate **Run now** action and a contextual menu for pausing, resuming, or deleting the schedule. |

### Filtering

- **Name search**: Real-time filtering matching job and schedule names.
- **Ownership filter**: Segmented toggle to switch between `All` jobs and `Owned by me`.

---

## Job Detail Page (`/jobs/<id>`)

Clicking any job in the list opens its dedicated detail screen, featuring two tabs and a right-hand details rail.

### Runs Tab

The **Runs** tab provides execution history and metrics for the selected job:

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
   - Columns: Start time, Run ID, Launched (`scheduler` or `manually`), Duration, Status badge, and Error message.

3. **Right Rail**:
   - **Job details**: Unique schedule ID with copy shortcut, Run as owner, and description.
   - **Schedules & triggers**: Plain-English cadence (e.g. `Every day at 00:00 UTC`), current state badge (`active` or `paused`), next scheduled run time, and inline Pause/Resume/Delete actions.
   - **Tags**: Workload tags.

### Tasks Tab

The **Tasks** tab provides a read-only code view of the task executed by the job (such as a Python script or SQL statement), along with mounted input tables, volumes, and destination output paths.

---

## Flat Runs History

The second top-level tab on `/jobs` retains the flat list of all recent job executions across the workspace, offering real-time status polling, duration tracking, sandbox compute nodes, and direct links to full process outputs (`stdout`, `stderr`, and committed output volume artifacts).
