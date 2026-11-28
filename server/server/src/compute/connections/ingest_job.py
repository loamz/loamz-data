# Ingests data from an external database connection into an Iceberg table using dlt.
# Written by the server, run by compute in the sandbox of a write lease:
# - Reaches the external database ONLY through loamz_doors.egress(connection) (no password in sandbox)
# - Reaches table catalog and storage ONLY through loamz_doors.start(workspace)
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
import duckdb  # noqa: E402
import loamz_doors  # noqa: E402

SPEC = json.loads(bytes.fromhex("__SPEC__").decode())

catalog, schema, table = SPEC["target"].split(".")
conn_name = SPEC["connection"]
kind = SPEC["kind"]
database = SPEC.get("database") or ("postgres" if kind == "postgres" else "")
username = SPEC.get("username") or "loamz"
source_spec = SPEC["source"]
mode = SPEC.get("mode", "replace")
key = SPEC.get("key")
target_exists = bool(SPEC.get("exists", False))

egress_host, egress_port = loamz_doors.egress(conn_name)
if kind == "postgres":
    driver = "postgresql+psycopg2"
elif kind == "mysql":
    driver = "mysql+pymysql"
else:
    sys.exit(f"unsupported connection kind: {kind}")

conn_url = f"{driver}://{username}:door@{egress_host}:{egress_port}/{database}"

staging_dir = "/tmp/ingest_staging"
os.makedirs(staging_dir, exist_ok=True)

tables = source_spec.get("tables") or []
query = (source_spec.get("query") or "").strip()

if tables:
    # Support schema.table or plain table names.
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

catalog_endpoint, storage_endpoint = loamz_doors.start(SPEC["workspace"])
con = duckdb.connect(
    ":memory:",
    config={
        "extension_directory": os.environ.get("DUCKDB_EXTENSIONS", "/opt/duckdb-extensions"),
        "autoinstall_known_extensions": "false",
        "autoload_known_extensions": "false",
    },
)
con.execute("LOAD httpfs")
con.execute("LOAD iceberg")
con.execute(
    f"CREATE SECRET door (TYPE s3, KEY_ID 'door', SECRET 'door', ENDPOINT '{storage_endpoint}', URL_STYLE 'path', USE_SSL false, REGION 'auto')"
)
con.execute(
    f"ATTACH '{catalog}' AS lake (TYPE iceberg, ENDPOINT '{catalog_endpoint}', TOKEN 'door', ACCESS_DELEGATION_MODE 'none')"
)

target = f'lake."{schema}"."{table}"'
if mode == "append":
    con.execute(f"INSERT INTO {target} SELECT * FROM read_parquet(?)", [parquet_files])
elif mode == "merge":
    con.execute("BEGIN")
    con.execute(
        f'DELETE FROM {target} WHERE "{key}" IN (SELECT "{key}" FROM read_parquet(?))',
        [parquet_files],
    )
    con.execute(f"INSERT INTO {target} SELECT * FROM read_parquet(?)", [parquet_files])
    con.execute("COMMIT")
elif mode == "replace" and target_exists:
    con.execute("BEGIN")
    con.execute(f"DELETE FROM {target}")
    con.execute(f"INSERT INTO {target} SELECT * FROM read_parquet(?)", [parquet_files])
    con.execute("COMMIT")
else:
    con.execute(f"CREATE TABLE {target} AS SELECT * FROM read_parquet(?)", [parquet_files])

rows = con.execute(f"SELECT count(*) FROM read_parquet(?)", [parquet_files]).fetchone()[0]
print(json.dumps({"rows": rows, "table": SPEC["target"], "connection": conn_name}))
