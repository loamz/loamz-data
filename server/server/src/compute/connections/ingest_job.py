# Ingests data from an external PostgreSQL connection into an Iceberg table using dlt.
# Written by the server, run by compute in the sandbox of a write lease:
# - Reaches PostgreSQL ONLY through loamz_doors.egress(connection) (no password in sandbox; runner handles TLS + auth)
# - Reaches table catalog and storage ONLY through the two doors (loamz_doors.Lake)
import glob
import json
import os
import sys

os.environ.setdefault("HOME", "/tmp")
os.environ.setdefault("DLT_DATA_DIR", "/tmp/dlt_data")
os.environ.setdefault("DLT_PROJECT_DIR", "/tmp/dlt_proj")
os.environ["RUNTIME__DLTHUB_TELEMETRY"] = "false"

sys.path.insert(0, "/inputs/job")
import dlt  # noqa: E402
from dlt.sources.sql_database import sql_database  # noqa: E402
import polars as pl  # noqa: E402
import loamz_doors  # noqa: E402

SPEC = json.loads(bytes.fromhex("__SPEC__").decode())

catalog, schema, table = SPEC["target"].split(".")
conn_name = SPEC["connection"]
kind = SPEC["kind"]
database = SPEC.get("database") or "postgres"
username = SPEC.get("username") or "loamz"
source_spec = SPEC["source"]
mode = SPEC.get("mode", "replace")
key = SPEC.get("key")
target_exists = bool(SPEC.get("exists", False))

if kind != "postgres":
    sys.exit(f"unsupported connection kind: {kind}")

egress_host, egress_port = loamz_doors.egress(conn_name)
conn_url = f"postgresql+psycopg2://{username}:door@{egress_host}:{egress_port}/{database}"

staging_dir = "/tmp/ingest_staging"
os.makedirs(staging_dir, exist_ok=True)

tables = source_spec.get("tables") or []
query = (source_spec.get("query") or "").strip()

if tables:
    src_resources = []
    for t in tables:
        if "." in t:
            s_name, t_name = t.split(".", 1)
            src_resources.append(sql_database(credentials=conn_url, schema=s_name, table_names=[t_name]))
        else:
            src_resources.append(sql_database(credentials=conn_url, table_names=[t]))
    dlt_source = src_resources[0] if len(src_resources) == 1 else src_resources
elif query:
    from sqlalchemy import create_engine, text

    @dlt.resource(name=table)
    def query_resource():
        engine = create_engine(conn_url)
        with engine.connect() as conn:
            res = conn.execute(text(query))
            cols = list(res.keys())
            for batch in iter(lambda: res.fetchmany(1000), []):
                yield [dict(zip(cols, row)) for row in batch]

    dlt_source = query_resource()
else:
    sys.exit("ingest source must specify tables or query")

pipeline = dlt.pipeline(
    pipeline_name=f"loamz_{conn_name}",
    destination=dlt.destinations.filesystem(bucket_url=staging_dir),
    dataset_name="staged",
)
pipeline.run(dlt_source, loader_file_format="parquet")

parquet_files = sorted(glob.glob(f"{staging_dir}/**/*.parquet", recursive=True))
if not parquet_files:
    sys.exit("dlt produced no parquet files from source")

# Polars reads what dlt staged and writes the table's data; PyIceberg commits through the catalog door.
source = pl.scan_parquet(parquet_files)
rows = source.select(pl.len()).collect().item()
lake = loamz_doors.Lake(SPEC["workspace"], catalog)
name = f"{schema}.{table}"
if mode in ("append", "merge") or (mode == "replace" and target_exists):
    target = lake.catalog.load_table(name)
    source = loamz_doors.fit(source, target)
    if mode == "append":
        source.sink_iceberg(target, mode="append", storage_options=lake.storage)
    elif mode == "merge":
        # The rows whose key comes again are replaced, in one commit with the new rows.
        keys = source.select(pl.col(key).drop_nulls().unique()).collect().to_series().to_list()
        source.sink_iceberg(target, mode="overwrite", overwrite_filter=pl.col(key).is_in(keys), storage_options=lake.storage)
    else:
        source.sink_iceberg(target, mode="overwrite", storage_options=lake.storage)
else:
    lake.create(name, source)

print(json.dumps({"rows": rows, "table": SPEC["target"], "connection": conn_name}))
