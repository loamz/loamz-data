# Connecting Polars to Loamz Data

Polars is Loamz Data's query engine. It connects to Loamz Data using the Apache Iceberg REST catalog protocol and vended S3 storage credentials.

---

## Prerequisites

- Python 3.10+ with `polars` and `pyiceberg` installed
- Network access to your Loamz Data server
- A valid bearer token or personal access token

---

## Connecting from Python

Use `pyiceberg.catalog.load_catalog` with `IcebergCatalogConfig.from_catalog` to scan any Iceberg table lazily:

```python
import polars as pl
from pyiceberg.catalog import load_catalog
from polars.io.iceberg import IcebergCatalogConfig

cat = load_catalog("loamz", type="rest", uri="<server>/api/v1/workspaces/<workspace-id>/iceberg",
                   warehouse="<catalog>", token="<token>")
df = pl.scan_iceberg("<schema>.<table>", catalog=IcebergCatalogConfig.from_catalog(cat)).collect()
```

---

## Querying with SQL (`pl.sql` / `SQLContext`)

Run SQL over scanned LazyFrames using `pl.sql` or `pl.SQLContext`:

```python
import polars as pl
from pyiceberg.catalog import load_catalog
from polars.io.iceberg import IcebergCatalogConfig

cat = load_catalog("loamz", type="rest", uri="http://127.0.0.1:8020/api/v1/workspaces/<workspace-id>/iceberg",
                   warehouse="nyc", token="<token>")
trips = pl.scan_iceberg("main.trips", catalog=IcebergCatalogConfig.from_catalog(cat))

ctx = pl.SQLContext(trips=trips)
df = ctx.execute("""
    SELECT
        date_trunc('day', pickup_ts) AS day,
        count(*) AS trip_count,
        round(sum(fare), 2) AS total_revenue
    FROM trips
    GROUP BY 1
    ORDER BY 1
""").collect()
```

You can also run a one-off query directly with `pl.sql`:

```python
df = pl.sql("SELECT count(*), avg(fare) FROM trips WHERE zone = 132").collect()
```

---

## Run it on Nanook

Distributed compute runs on **Polars Nanook** (a local Ray cluster, Kubernetes, your own AWS account, or Nanook serverless; serverless reaches only AWS S3, so tables in Cloudflare R2 use the other three).

Pass a Nanook compute context to `.remote(ctx)` to execute a LazyFrame on the cluster instead of locally:

```python
import polars_nanook as pn

ctx = pn.Context(...)
df = (
    pl.scan_iceberg("main.trips", catalog=IcebergCatalogConfig.from_catalog(cat))
    .filter(pl.col("zone") == 132)
    .group_by("day")
    .agg(pl.len().alias("trip_count"), pl.col("fare").sum().alias("total_revenue"))
    .remote(ctx)
    .collect()
)
```

---

## How Vended Credentials Work

When Polars plans a query against an Iceberg table:
1. `pyiceberg` sends an HTTP request to the Loamz Iceberg REST endpoint (`/api/v1/workspaces/<workspace-id>/iceberg/v1/<catalog>/namespaces/<schema>/tables/<table>`).
2. Loamz Data verifies your access privileges for that table.
3. Loamz Data vends short-lived, prefix-scoped S3 credentials granting read access only to that table's directory in object storage.
4. Polars reads Parquet files directly from storage with range-request parallelization. Your storage credentials expire automatically after the session.
