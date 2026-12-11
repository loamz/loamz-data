#!/usr/bin/env -S uv run --quiet --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["polars==2.1.0", "pyiceberg[pyarrow]==0.12.0"]
# ///
"""Puts real data into the dev workspace so there is something to look at: the NYC yellow taxi trips (the TLC's public Parquet files) as
nyc.main.trips, and the taxi zones as nyc.main.zones, in the organization acme's workspace Main. The rows are written through the
catalog the way any Iceberg client would (PyIceberg, with Polars reading the files), so they land in the workspace's own prefix in RustFS.
Needs the dev stack running (scripts/dev.sh), uv and internet. Safe to run again: it stops if the table is there.

  scripts/sample_data.py [months]        default 1 (January 2025, about 3.5 million trips, 60 MB)
"""
import json, os, subprocess, sys, urllib.error, urllib.request
from datetime import datetime

import polars as pl
from pyiceberg.catalog.rest import RestCatalog

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
API = os.environ.get("LOAMZ_API", "http://127.0.0.1:8020")
TLC = "https://d37ci6vzurychx.cloudfront.net"
months = int(sys.argv[1]) if len(sys.argv) > 1 and sys.argv[1].isdigit() else 1
tok = subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), "ana"], text=True).strip().splitlines()[-1]


def call(method, path, body=None, ok=(200, 201, 204, 409)):
    req = urllib.request.Request(API + path, method=method, data=json.dumps(body).encode() if body is not None else None,
                                 headers={"Authorization": "Bearer " + tok, "Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=60) as r:
            raw = r.read()
            return json.loads(raw) if raw else None
    except urllib.error.HTTPError as e:
        if e.code in ok:
            return None
        sys.exit(f"{method} {path} -> {e.code}: {e.read()[:200]!r}")


me = call("GET", "/api/v1/me")
ws = next((w["id"] for w in me["workspaces"] if w["org_alias"] == "acme" and w["name"] == "Main"), None)
if not ws:
    sys.exit("ana has no workspace Main in acme: open the console as ana once, then run this again")
W = f"/api/v1/workspaces/{ws}"
items = lambda parent: (call("GET", f"{W}/securables?parent_id={parent}") or {"items": []})["items"]
cat = next((c["id"] for c in items("") if c["name"] == "nyc"), None)
if not cat:
    cat = call("POST", f"{W}/securables", {"kind": "catalog", "parent_id": "", "name": "nyc"})["id"]
schema = next((s["id"] for s in items(cat) if s["name"] == "main"), None)
if not schema:
    schema = call("POST", f"{W}/securables", {"kind": "schema", "parent_id": cat, "name": "main"})["id"]
if any(t["name"] == "trips" for t in items(schema)):
    sys.exit("nyc.main.trips is already there")

catalog = RestCatalog("nyc", uri=f"{API}{W}/iceberg", warehouse="nyc", token=tok)


def create(name, frame):
    table = catalog.create_table(name, schema=frame.to_arrow(compat_level=pl.CompatLevel.oldest()).schema)
    frame.write_iceberg(table, mode="append")


if not catalog.table_exists("main.zones"):
    zones = pl.read_csv(f"{TLC}/misc/taxi_zone_lookup.csv")
    create("main.zones", zones.select(zone=pl.col("LocationID").cast(pl.Int32), borough="Borough", name="Zone", service_zone="service_zone"))
files = [f"{TLC}/trip-data/yellow_tripdata_2025-{m:02d}.parquet" for m in range(1, months + 1)]
trips = (
    pl.scan_parquet(files)
    .filter(pl.col("tpep_pickup_datetime") >= datetime(2025, 1, 1))
    .select(
        pickup_ts=pl.col("tpep_pickup_datetime").cast(pl.Datetime("us")),
        dropoff_ts=pl.col("tpep_dropoff_datetime").cast(pl.Datetime("us")),
        zone=pl.col("PULocationID").cast(pl.Int32),
        dropoff_zone=pl.col("DOLocationID").cast(pl.Int32),
        passengers=pl.col("passenger_count").cast(pl.Int32),
        distance=pl.col("trip_distance").cast(pl.Float64),
        fare=pl.col("fare_amount").cast(pl.Float64),
        tip=pl.col("tip_amount").cast(pl.Float64),
        total=pl.col("total_amount").cast(pl.Float64),
    )
    .collect()
)
create("main.trips", trips)
print(f"nyc.main.trips: {trips.height:,} trips, and nyc.main.zones, in acme / Main")
