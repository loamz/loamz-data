# Legacy schedules removal

The pipeline replacement is in `34916dfc`. The legacy schedule definitions are dropped without conversion. Set a pipeline's cron for recurring work and use its `notify` block for email or webhook failure alerts.

## Removed routes

All paths below used the workspace prefix `/api/v1/workspaces/{ws}`.

| Method | Path | Removed behavior |
| --- | --- | --- |
| GET | `/schedules` | List a person's schedules or list all as workspace admin |
| POST | `/schedules` | Create an immutable SQL, Python job, maintenance or folder ingest schedule |
| PUT | `/schedules/{id}/pause` | Stop future firings |
| PUT | `/schedules/{id}/resume` | Recalculate the next firing and make the schedule active |
| POST | `/schedules/{id}/run` | Queue one manual firing without moving the timetable |
| DELETE | `/schedules/{id}` | Remove the definition and cancel pending firing tasks |
| GET | `/schedules/{id}/alerts` | List up to 100 recorded failure notifications |

## Removed fields

- Create body: `name`, `cron`, `interval_seconds`, `sql`, `job`, `maintenance`, `ingest` and `webhook_ref`. The nested maintenance fields were `table_id`, `action` and `older_than`. The ingest fields were `volume`, `folder`, `format`, `target`, `max_files` and `target_compute`.
- Schedule response: `id`, `name`, `owner`, `definition`, `created_ms`, `state`, `cadence_kind`, `cadence`, `next_run_ms`, `alerts_enabled` and `last_error`. The old tagged definitions had `kind` and variant fields such as `sql`, `script`, `file`, `python_path` and nested `ingest`.
- Run-now response: its `task_id` and the task kind `schedule.run` through the organization task API. Drop, erase and system export work continue using lifecycle tasks.
- Schedule alert response: `id`, `run_id`, `state`, `created_ms`, `sent_ms` and `last_error`. Webhook deliveries also carried `schedule_id`.
- Run responses: `launched` (`manual` or `scheduler`) and `schedule_id`. System table `system.compute.runs` loses `schedule` and retains `pipeline`.

## Removed behavior and code

- The due-schedule loop, database leasing and missed interval coalescing, overlap suppression, the schedule owner's identity reconstruction, automatic pause on permission loss, schedule state changes, schedule firing audit events and schedule-specific person erasure branches.
- Schedule-specific failure recording and webhook scheduling, leases, cooldown, retry, delivery and audit events. Workspace alerts and the system-table refresh continue. Webhook parsing and address checks stay in the alert notifier. The old lifecycle cron helpers duplicated the alert module's helpers and were removed.
- The legacy `schedules`, `schedule_alerts` and `ingest_seen` tables, queued `schedule.run` tasks and `tasks.alert_ref`. Migration 0233 clears old `runs.schedule_task_id` links. The nullable physical column is unused and remains because SQLite cannot drop a column with an inline unique constraint without rebuilding the runs table and its dependencies.
- The schedule integration module and schedule-only portions of compute, roles, connections and alert tests. API docs and schedule examples in the SDK docs, sample-data script and console guide were removed or replaced. Historical audit records are retained.

For the console and browser test, remove schedule CRUD and alert-history requests, schedule jobs and breadcrumbs, run badges and filters based on `launched` or `schedule_id`, and the schedule sample. Folder ingest uses `ingest_files`, maintenance uses `maintenance`, job options use `secrets`, `connections` and `arguments`, and failure notifications use pipeline `notify`. Existing pipeline cron, trigger history and pause/resume routes stay.

## Verification so far

- Focused pipeline suite on SQLite. `test result: ok. 10 passed; 0 failed; 10 ignored; 0 measured; 436 filtered out; finished in 0.40s`.
- Regenerated the API reference and ran its check. `Success: All 216 endpoints verified in docs-site/docs/api/`.
- The tests exercise dispatch and durable claims. They do not run the new batch job inside gVisor. No browser validation or service lifecycle commands were run.

## Changed in review

- A file claimed by a run that failed, was cancelled or timed out is taken again by the next try (a retry had reported success with nothing loaded). The files of one run now land in one statement.
- A `job` step also takes `inputs`, `table_writes` and `timeout_s`, which scheduled jobs could.
- The Python SDK and CLI schedule commands are removed. The console makes one-step pipelines where it made schedules.
