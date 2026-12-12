# How much data does a taxi question move?

**Review draft · 1 of 2 · Measured baseline**

The ten answers each fit in 225 bytes. The biggest saving is inside Data. Finding the first and last pickup read 16.35 MB for two timestamps. Counting trips already skipped Parquet entirely.

### What runs today

- Agents at `7f5ab591`, under `rs/crates/server/src`, holds the run token and catalog scope in `platform/data/tools.rs`. Describe returns columns. Query submits SQL, polls if needed and returns up to 50 rows by default, 200 maximum. `tools.rs` clips at 20,000 characters. Neither limit meters cumulative bytes. `code.rs` and `../../sandbox/src/lib.rs` describe a separate gVisor interpreter. The old design's metered Data socket is unverified.
- Data at `fd31d774`, under `server/`, rewrites reads for filters and masks in `server/src/compute/sql.rs`. The runner's `runner/src/nanook/nanook_sql.py` registers leased Iceberg scans, collects limit plus one remotely or exports the full result. Its direct reads bypass the job socket in `runner/src/broker.rs`. Broker counters alone miss them.
- `server/src/bi/flight.rs` serves authenticated Arrow results. Proposal 0006 describes signed downloads. Neither is a run-scoped continuation in the Agents query tool.

### One cold query per question

| Question about nyc.main.trips | Answer B | Store B | Answer cap B | Store cap B |
|---|---:|---:|---:|---:|
| 1 How many trips? | 78 | 8,544 | 128 | 16,384 |
| 2 First and last pickup? | 225 | 16,350,311 | 256 | 16,384 |
| 3 Missing passenger counts? | 77 | 439,469 | 128 | 16,384 |
| 4 Mean distance in miles? | 81 | 5,024,206 | 128 | 5,500,000 |
| 5 Sum of fares? | 88 | 4,230,250 | 128 | 4,700,000 |
| 6 Trips with a positive tip? | 78 | 3,983,689 | 128 | 4,400,000 |
| 7 Five busiest pickup zones? | 164 | 2,757,108 | 256 | 3,100,000 |
| 8 Trips per passenger count? | 211 | 838,804 | 256 | 950,000 |
| 9 Mean total from zone 132? | 81 | 8,602,864 | 128 | 9,500,000 |
| 10 Top three destinations from 132? | 140 | 5,993,191 | 192 | 6,600,000 |

I ran local Polars 2.2.0 SQL on the January 2025 TLC file using the projection and Iceberg write in `scripts/sample_data.py`. The 3,475,205 rows occupied one 56,912,690-byte Parquet file. A counting proxy summed RustFS response bodies including metadata and repeated ranges. Answer bytes count the compact UTF-8 tool result once, using the runner's preview and the Agents JSON shape. No sandbox transfer. This excludes HTTP envelopes, model replay and remote Nanook execution. [SQL and method](agent-data-path-handoff.md).

<div style="break-after: page"></div>

## Choosing the cheapest correct answer

**Review draft · 2 of 2 · Proposed Rust changes**

Tell the model “Describe only if the schema is unknown. Ask for one aggregate or a bounded ranking. Request bins for plots. Refer to a previous result by ID. Ask for a slice only for work that needs individual values.” Data decides from the parsed statement and current permissions. The model cannot select a weaker policy or raise a limit.

1. **Use exact metadata.** Authorize and audit through the statement path. Pin the snapshot. Keep Polars' count plan for Q1. For Q3 reuse the SELECT and restriction checks in `server/server/src/storage/tables/service.rs::column_stats` and the field IDs in `manifests.rs`. Require complete live-file metrics, no deletes, no rules and an unchanged field type. Fall back on uncertainty. For Q2 require a trusted writer that guarantees exact timestamp extrema. A second seed's file metrics matched SQL, including the last pickup on February 1 at 00:00:44. That match alone cannot certify other writers.
2. **Push computation into Polars.** Otherwise run the governed lazy plan with projection, predicates, grouping and top K. Return the small answer inline. Q4–10 allow roughly 10% storage headroom on this fixture. Q2–3 target metadata only. Restricted queries have separate scan budgets. Never disclose unrestricted statistics or cost hints.
3. **Keep intermediates in Data.** For explicit reuse or oversized results, save private Arrow under a run quota. Return an opaque ID and schema. Bind it to organization, workspace, principal, agent run, source snapshots and effective policy. Reauthorize every read, including cache hits, and before release. On mismatch return 404 and discard. Expire after 15 minutes or run end, whichever comes first. Delete on close and sweep orphans. Polars can scan the result for the next step.
4. **Bound exceptions.** Only the Agents host holds the Data token. It relays an authorized projection and row range through run-local IPC. No signed URLs or credentials reach code or model. Reserve bytes atomically across calls and retries before delivery. On overflow return a bounded request to aggregate. Record actual object reads at storage egress by question, including workers and scratch. Count every delivered tool payload and slice.

Skip a second lazy language and worker UDFs to keep one governed planner. Defer sketches, rollups, prefetch and shared caches until workloads justify approximation or invalidation costs. These small answers give no reason to add mmap, colocated sandboxes, parallel Flight or another MCP surface.

### First slice for approval

Recognize only Q3's single-table `COUNT(*) WHERE field IS NULL` shape. Sum complete null counts in Rust. Preserve the existing result schema and audit. In a cold integration test compare against forced Polars on the same snapshot, assert **540,149**, no Parquet GET, ≤16,384 store bytes and ≤128 tool bytes. Fail on missing counters or either overrun. Test a filter, a mask, missing metrics and deletes against governed SQL, and revoked SELECT for 404. No handles or new API in this slice.
