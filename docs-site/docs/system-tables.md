# System tables

Use the workspace's `system` catalog to query activity with SQL or build a dashboard in Superset. To count the terminal runs exported so far, run:

```sql
SELECT count(*) FROM system.compute.runs;
```

The server writes these read-only Iceberg tables. Workspace admins can read them by default. To share a table, grant the reader role on the catalog, schema, or table. A table read requires catalog and schema usage plus `SELECT`. SQL also requires the workspace's `sql-access` entitlement and usable compute. A caller without access cannot see the catalog. Users cannot rename or drop it, add objects to it, or write its data.

| Table | Columns |
| --- | --- |
| `system.compute.runs` | `id`, `kind`, `state`, `submitted_by`, `target`, `started`, `finished`, `queued_ms`, `run_ms`, `schedule`, `pipeline` |
| `system.ai.gateway_calls` | `endpoint`, `person`, `at`, `input_tokens`, `output_tokens`, `cost_microusd`, `status` |
| `system.ai.serving_calls` | `endpoint`, `person`, `at`, `latency_ms`, `status`, `bytes` |
| `system.access.lineage` | `source`, `target`, `source_kind`, `target_kind`, `at` |
| `system.access.audit` | `at`, `actor`, `action`, `target`, `outcome` |

Timestamps are Unix epoch milliseconds. Serving `bytes` totals the request and response sizes. Divide the estimated gateway cost by 1,000,000 to get USD. The tables contain activity metadata. SQL text, run output, AI payloads and audit hashes are excluded.

The exporter normally runs every three minutes and publishes up to 500 new rows per table per pass. A backlog or a failed export can increase the delay. Runs appear after they reach a terminal state, so the live runs API can have additional queued or running entries. Lineage shows edges between objects resolved in the workspace. The audit export includes only supported action and target pairs that the server can verify belong to this workspace. The organization audit log remains the complete record.

Erasing a person removes the old system table snapshots and files from active storage. Provider-retained versions or backups follow the deployment’s retention policy. Tables may read as empty until the exporter rebuilds them from the retained records.
