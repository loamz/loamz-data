#!/usr/bin/env -S uv run --quiet --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["polars==2.1.0", "pyiceberg[pyarrow]==0.12.0"]
# ///
"""Puts one week of NYC yellow taxi trips into a Loamz Data workspace as the table nyc.main.yellow_trips, the way any Iceberg client would:
the catalog and schema are made through the API, then the rows are written through the catalog (so they land in the workspace's store).

The trips are read with Polars from a folder of Parquet files (an Iceberg table's `data/` folder is one) on an S3 endpoint, and written
with PyIceberg; `uv` fetches both. Keys and the token come from the environment, never the command line:

  LZ_TOKEN=… SRC_KEY=… SRC_SECRET=… scripts/nyc_week.py http://127.0.0.1:8020 <workspace name or id> [first day, default 2025-03-03]

SRC_ENDPOINT (default 127.0.0.1:8333, no TLS) and SRC_PREFIX (default s3://warehouse/main.nyc/yellow_trips/data) say where they are.
A week is seven days from the first day, by pickup time. Run once: the table is not replaced."""
import datetime as dt, json, os, re, sys, urllib.request

import polars as pl
from pyiceberg.catalog.rest import RestCatalog

base, which = sys.argv[1].rstrip("/"), sys.argv[2]
first = dt.date.fromisoformat(sys.argv[3]) if len(sys.argv) > 3 else dt.date(2025, 3, 3)
token = os.environ["LZ_TOKEN"]
prefix = os.environ.get("SRC_PREFIX", "s3://warehouse/main.nyc/yellow_trips/data")


def api(method: str, path: str, body: dict | None = None) -> dict:
    req = urllib.request.Request(base + path, method=method, data=json.dumps(body).encode() if body is not None else None,
                                 headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
    return json.load(urllib.request.urlopen(req))


me = api("GET", "/api/v1/me")
ws = which if re.fullmatch(r"[0-9a-f-]{36}", which) else next(w["id"] for w in me["workspaces"] if w["name"] == which)
W = f"/api/v1/workspaces/{ws}"


def ensure(kind: str, parent: str, name: str) -> str:
    for s in api("GET", f"{W}/securables?parent_id={parent}")["items"]:
        if s["name"] == name and s["kind"] == kind:
            return s["id"]
    return api("POST", f"{W}/securables", {"kind": kind, "parent_id": parent, "name": name})["id"]


catalog = ensure("catalog", "", "nyc")
ensure("schema", catalog, "main")

source = {
    "aws_endpoint_url": "http://" + os.environ.get("SRC_ENDPOINT", "127.0.0.1:8333"),
    "aws_access_key_id": os.environ["SRC_KEY"],
    "aws_secret_access_key": os.environ["SRC_SECRET"],
    "aws_region": "us-east-1",
    "aws_allow_http": "true",
}
start = dt.datetime.combine(first, dt.time())
week = (
    pl.scan_parquet(f"{prefix}/**/*.parquet", storage_options=source)
    .filter(pl.col("tpep_pickup_datetime").is_between(start, start + dt.timedelta(days=7), closed="left"))
    .collect()
)
# Iceberg keeps times in microseconds.
week = week.cast({n: pl.Datetime("us", t.time_zone) for n, t in week.schema.items() if isinstance(t, pl.Datetime) and t.time_unit == "ns"})
lake = RestCatalog("nyc", uri=f"{base}{W}/iceberg", warehouse="nyc", token=token)
table = lake.create_table("main.yellow_trips", schema=week.to_arrow(compat_level=pl.CompatLevel.oldest()).schema)
week.write_iceberg(table, mode="append")
print(f"nyc.main.yellow_trips: {week.height:,} trips from {first} for seven days")
