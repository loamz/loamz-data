# Agent data path handoff

- **Changed** — [Two-page review draft](agent-data-path-design.md). First slice now delivers governed Arrow to the conversation's offline interpreter. No product code.
- **Decision** — Isolate each run's workspace. The ordinary conversation folder is persistent and downloadable. Removing just the original file leaves Python variables, open descriptors and copies.
- **Limits** — One unrestricted public snapshot. The byte totals measure query payloads and storage bodies. No chat envelopes, replay, manual retranscription or Python stdout. The proposed budget, polling and cleanup still require implementation. Polling leaves a revocation window.
- **Checks** — Four additional local workflows after the accepted ten. No live model, distributed Nanook, IAM or sandbox tests. Documentation only per tasks/README.md, so no full-check report.

## Source checks

- Agents `c854a1f9` under rs/crates. In server/src, platform/data/tools.rs builds query with a scoped credential, sends SQL and limit, and returns columns, rows and truncation. code.rs opens the interpreter. startup.rs supplies the optional local volume. Compare platform/mod.rs, platform/standalone/mod.rs and platform/data/mod.rs for uploads. sandbox/src/model.rs permits a /workspace mount. sandbox/src/exec.rs disables networking. sandbox/rootfs/requirements.in lists NumPy, pandas, Matplotlib and openpyxl. Add and pin PyArrow in the image for this proposal.
- Data `fd31d774` under server. server/src/compute/sql.rs applies policies. In server/src/compute/service.rs, result_link calls require_detail, which checks current access and compares newly guarded SQL to the original. The signed link lasts five minutes. expire_results handles Data's separate day-old or erased exports. Local cleanup must not rely on that job. Never persist or reuse the signed link.
- runner/src/nanook/nanook_sql.py reads Iceberg directly with a lease, collects limit plus one or writes a full Arrow stream. The job socket in runner/src/broker.rs cannot measure those direct reads. server/src/bi/flight.rs serves authenticated BI clients. Neither delivers results to Agents Python. See proposal 0006 for the export path.

## Measurement recipe

Download `https://d37ci6vzurychx.cloudfront.net/trip-data/yellow_tripdata_2025-01.parquet` (SHA-256 `9af277e4c0d3f9deb30644da822981e1e7df6af58313170fd3aa8a474485488a`). Use scripts/sample_data.py's filter, casts and create function with a PyIceberg 0.12.0 SQLite catalog over temporary RustFS, PyArrow 26.0.1 and Polars 2.2.0 as in scripts/ci-nanook.sh. Disable the metadata cache with `POLARS_ICEBERG_METADATA_FILE_CACHE_MB=0`. Use the PyIceberg planner.

For each statement create a fresh SQLContext with file reads and writes disabled. Register `pl.scan_iceberg(metadata_location, storage_options=opts)` as T (quoted full name below). Route both readers through a loopback HTTP counter. Reset before registration and sum actual GET body lengths, including duplicates, through local `.head(limit + 1).collect()`. HEAD adds zero. Each read included 1,890 + 1,772 + 4,882 metadata bytes. Measure `len(json.dumps(dict(columns=columns(df),rows=rows,truncated=truncated),separators=(',',':')).encode())` using nanook_sql.py's columns and `rows,truncated=preview(df,limit)`. All answers were ASCII and fit without clipping. This measures the shared answer content at the tool boundary, excluding run records, headers and prompts.

Use limit 50 for Q1–12 and 200 for Q13–14. Replace T with `"nyc.main.trips"` in each statement.

```sql
SELECT count(*) n FROM T;
SELECT min(pickup_ts) first_ts, max(pickup_ts) last_ts FROM T;
SELECT count(*) n FROM T WHERE passengers IS NULL;
SELECT round(avg(distance),2) miles FROM T;
SELECT round(sum(fare),2) fares FROM T;
SELECT count(*) n FROM T WHERE tip > 0;
SELECT zone, count(*) n FROM T GROUP BY zone ORDER BY n DESC, zone LIMIT 5;
SELECT passengers, count(*) n FROM T GROUP BY passengers ORDER BY passengers;
SELECT round(avg(total),2) paid FROM T WHERE zone = 132;
SELECT dropoff_zone, count(*) n FROM T WHERE zone = 132 GROUP BY dropoff_zone ORDER BY n DESC, dropoff_zone LIMIT 3;
```

Cross-check with `catalog.load_table("main.trips").inspect.files().select(["record_count","readable_metrics"])`. The sole file recorded 540,149 passenger nulls and pickup bounds from 2025-01-01 00:00:00 through 2025-02-01 00:00:44.

## Additional workflows

Same source checksum, projection and counters on a fresh seed. Each step used the preceding JSON where needed. Only the query tool payload reaches the agent in this measurement. The plot and regression used local Python after extracting rows from that payload. The current Rust interpreter has no automatic way to do that.

```sql
-- Q11. Plot the 40 means against half-mile bins.
SELECT floor(distance*2) bin, round(avg(fare),2) mean_fare FROM T
WHERE distance > 0 AND distance < 20 AND fare > 0
GROUP BY floor(distance*2) ORDER BY bin;

-- Q12. Run Q7, then insert its five zone IDs.
SELECT zone, round(avg(tip),2) mean_tip FROM T
WHERE zone IN (161,237,236,132,230) GROUP BY zone ORDER BY mean_tip DESC, zone;

-- Q13. Repeat at offsets 0, 200, 400, 600 and 800.
SELECT distance, fare FROM T WHERE distance > 0 AND distance < 20 AND fare > 0
ORDER BY pickup_ts, distance, fare LIMIT 200 OFFSET 0;

-- Q14. The first page reports truncated=true and ends at zone 204.
SELECT zone, count(*) n FROM T GROUP BY zone ORDER BY zone;
SELECT zone, count(*) n FROM T WHERE zone > 204 GROUP BY zone ORDER BY zone;
```

| Workflow | Tool bytes by call | Storage bytes by call | Checked outcome |
|---|---|---|---|
| Q11 | 618 | 8,983,768 | SVG line with 40 points, first and last means 8.35 and 73.31 |
| Q12 | 164 + 162 | 2,757,108 + 6,470,109 | Zone 132 led at 8.71 |
| Q13 | 2,428 + 2,408 + 2,413 + 2,412 + 2,404 | 5 × 25,063,391 | Python least squares on 1,000 rows gave fare = 6.22618 + 3.79315 × miles |
| Q14 | 2,056 + 747 | 2 × 2,757,108 | 200 + 61 distinct zones, counts summed to 3,475,205 |

For the proposed Q13 test use LIMIT 1000 without OFFSET and compare the fit on this unrestricted fixture. Test policy parity separately with restricted rows and masked values. Per-question delivery caps count each exported file once plus the compact query receipt or inline answers. The model receives only the receipt on file delivery. Storage caps include metadata, source reads and the host's read of the exported object. All caps are targets, not measured export performance.

## First-slice verification

The local comparison used Q13 with one LIMIT 1000 query and wrote the same Arrow IPC stream format as Nanook. The file was 16,368 bytes. Cold RustFS reads totaled 25,079,756 bytes including the authenticated export GET. The offline gVisor test read this file with PyArrow and reproduced the baseline coefficients. The local comparison combines actual object reads with a separate sandbox test.

Data integration coverage exercises authenticated streaming, revocation, and deletion after the retention boundary. Data keeps its export for 24 hours from completion and deletes it on the next eligible cleanup pass or on cleanup after erasure.
