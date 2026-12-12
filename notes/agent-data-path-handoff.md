# Agent data path handoff

- **Changed** — [Phase 1 design](agent-data-path-design.md) and baseline only. Review Q3 before implementation. Complete null counts are simpler to verify than timestamp bounds.
- **Limits and risks** — One public snapshot, unrestricted, local execution. Metadata sizes vary slightly on reseed. No production changes. Treating partial metrics as exact could leak or misstate results.
- **Checks** — Ran ten real queries and independently checked file metrics on a fresh seed. No live Agents, model, distributed Nanook, IAM or sandbox tests. Documentation only per tasks/README.md, so no full-check report.

## Measurement recipe

Download `https://d37ci6vzurychx.cloudfront.net/trip-data/yellow_tripdata_2025-01.parquet` (SHA-256 `9af277e4c0d3f9deb30644da822981e1e7df6af58313170fd3aa8a474485488a`). Use scripts/sample_data.py's filter, casts and create function with a PyIceberg 0.12.0 SQLite catalog over temporary RustFS, PyArrow 26.0.1 and Polars 2.2.0 as in scripts/ci-nanook.sh. Disable the metadata cache with `POLARS_ICEBERG_METADATA_FILE_CACHE_MB=0`. Use the PyIceberg planner.

For each statement create a fresh SQLContext with file reads and writes disabled. Register `pl.scan_iceberg(metadata_location, storage_options=opts)` as T (quoted full name below). Route both readers through a loopback HTTP counter. Reset before registration and sum actual GET body lengths, including duplicates, through local `.head(51).collect()`. HEAD adds zero. Each read included 1,890 + 1,772 + 4,882 metadata bytes. Measure `len(json.dumps(dict(columns=columns(df),rows=rows,truncated=truncated),separators=(',',':')).encode())` using nanook_sql.py's columns and `rows,truncated=preview(df,50)`. All answers were ASCII and fit without clipping. This measures the shared answer content at the tool boundary, excluding run records, headers and prompts.

Replace T with `"nyc.main.trips"` in each statement.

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
