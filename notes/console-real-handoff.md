# Handoff: Console Against Real Server (`task/console-real`)

## Summary of Fixes
Fixed the Alerts contract and permission mismatches in `web/src/api.ts`, `web/src/components/alerts/AlertNotifyEditor.tsx`, `web/src/components/alerts/AlertBits.tsx`, `web/src/components/alerts/AlertCadencePicker.tsx`, `web/src/screens/alerts/AlertsList.tsx`, and `web/src/screens/alerts/AlertDetail.tsx`:
- `AlertDraft` now sends exactly one of `cron` or `interval_seconds` (no `cadence_kind`/`cadence`).
- `AlertNotify` supports `webhook` (`webhooks/<workspace id>/<name>#<key>`) or `email` (no `"both"`).
- `checkAlert` (`POST .../alerts/{id}/check`) reads the returned `Alert` (`last_state`, `last_value`, `last_error`, `last_checked_ms`).
- `pauseAlert` and `resumeAlert` expect `204 No Content` via `none(...)`.
- Owner-only actions (`Run now`, `Save changes`, `Edit`, `Resume`) are hidden for non-owners; `Pause` and `Delete` are shown only to owner or workspace admin.
- Redacted alerts (`redacted: true`) and hidden `notify` (non-owner) render safely without crashing.

## Browser Verification Matrix (`http://127.0.0.1:8020` via temporary Vite on port 5181)

| Area | Action | Caller | Worked in browser? | Notes |
|---|---|---|---|---|
| Alerts | List alerts | ana | Yes | Loaded list cleanly |
| Alerts | Create alert (`SELECT 150 AS total`) | ana | Yes | Created and navigated to `/alerts/{id}` |
| Alerts | Run now (`POST .../check`) | ana | Yes | Displayed verdict banner and updated history |
| Alerts | Save changes (`PUT .../alerts/{id}`) | ana | Yes | Saved and showed success toast |
| Alerts | Pause (`PUT .../pause`) | ana | Yes | 204 handled; button switched to Resume |
| Alerts | Resume (`PUT .../resume`) | ana | Yes | 204 handled; button switched to Pause |
| Alerts | History tab (`GET .../history`) | ana | Yes | History table rendered check entry |
| Alerts | List shared alert | bob | Yes | Shared alert visible; `notify` shown as `Hidden` |
| Alerts | Open shared alert detail (non-owner) | bob | Yes | No crash; `Save changes`, `Run now`, `Pause` hidden; `notify` hidden |
| Alerts | Delete alert (`DELETE .../alerts/{id}`) | ana | Yes | Deleted and returned to `/alerts` |
| Pipelines | List pipelines | ana | Yes | Loaded cleanly |
| Pipelines | Create pipeline (`console_real_pipe`) | ana | Yes | Created and opened `/pipelines/{id}` |
| Pipelines | Detail tabs (Runs, Graph, Definition, Permissions, Audit) | ana | Yes | All 5 tabs rendered without error |
| Pipelines | Drop pipeline | ana | Not verified via UI button | Cleaned up via `DELETE /pipelines/{id}` (API 204) |
| Pipelines | Run now / Pause / Resume / Cancel / Retry step | ana | Not checked | Requires live Airflow scheduler/worker executing DAG runs |
| Table Quality | Open Quality tab on table | ana | Yes | Loaded `/tables/{id}/quality` without error |
| Table Lineage | Open Lineage tab on table | ana | Yes | Loaded `/securables/{id}/lineage` without error |

## What Was Not Checked
- **Airflow DAG run execution**: Triggering a pipeline run (`Run now`), cancelling, and retrying a step were not exercised end-to-end against a running Airflow worker.
- **Redacted alert in browser**: Tested `redacted: false` shared alert as `bob`; `redacted: true` (when `bob` lacks table `SELECT`) was verified by inspection and safe null/undefined guards in `AlertDetail.tsx` and `AlertsList.tsx`.
- **Webhook notification delivery**: Webhook reference format (`webhooks/<ws>/<name>#<key>`) was updated in `AlertNotifyEditor.tsx`; live webhook secret creation in OpenBao and delivery were not tested.
