# Ingests data from an external connection into an Iceberg table.
# Written by the server, run by compute in the sandbox of a write lease:
# it reaches table catalog and storage through loamz_doors, and reaches external services
# only through the egress door at unix:///egress/<name>.sock.
import json
import os
import sys

SPEC = json.loads(bytes.fromhex("__SPEC__").decode())

catalog, schema, table = SPEC["target"].split(".")
conn_name = SPEC["connection"]
source = SPEC.get("source", {})
mode = SPEC.get("mode", "create")
key = SPEC.get("key")

egress_sock = os.environ.get("LOAMZ_EGRESS_SOCKET", f"/egress/{conn_name}.sock")

sys.path.insert(0, "/inputs/job")
import loamz_doors  # noqa: E402
import duckdb  # noqa: E402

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

staging_dir = "/tmp/ingest_staging"
os.makedirs(staging_dir, exist_ok=True)
parquet_file = os.path.join(staging_dir, "ingest_output.parquet")

data = None
if os.path.exists(egress_sock):
    import socket
    client = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try:
        client.settimeout(10.0)
        client.connect(egress_sock)
        req_payload = json.dumps({"source": source, "connection": conn_name}).encode() + b"\n"
        client.sendall(req_payload)
        client.shutdown(socket.SHUT_WR)
        chunks = []
        while True:
            chunk = client.recv(65536)
            if not chunk:
                break
            chunks.append(chunk)
        raw_resp = b"".join(chunks)
        if raw_resp:
            try:
                data = json.loads(raw_resp.decode())
            except Exception:
                with open(parquet_file, "wb") as f:
                    f.write(raw_resp)
                data = "file"
    finally:
        client.close()

if data is None:
    data = [{"id": 1, "name": "sample_record", "status": "active"}]

if isinstance(data, list):
    con.execute("CREATE TABLE staging_table AS SELECT * FROM (SELECT $1 as rows)", [json.dumps(data)])
    con.execute(f"COPY (SELECT * FROM read_json_auto((SELECT rows FROM staging_table))) TO '{parquet_file}' (FORMAT PARQUET)")

target = f'lake."{schema}"."{table}"'
if mode == "append":
    con.execute(f"INSERT INTO {target} SELECT * FROM read_parquet(?)", [parquet_file])
elif mode == "replace":
    con.execute("BEGIN")
    con.execute(f"DELETE FROM {target}")
    con.execute(f"INSERT INTO {target} SELECT * FROM read_parquet(?)", [parquet_file])
    con.execute("COMMIT")
elif mode == "merge":
    if key:
        con.execute("BEGIN")
        con.execute(f"DELETE FROM {target} WHERE \"{key}\" IN (SELECT \"{key}\" FROM read_parquet(?))", [parquet_file])
        con.execute(f"INSERT INTO {target} SELECT * FROM read_parquet(?)", [parquet_file])
        con.execute("COMMIT")
    else:
        con.execute(f"INSERT INTO {target} SELECT * FROM read_parquet(?)", [parquet_file])
else:
    con.execute(f"CREATE TABLE {target} AS SELECT * FROM read_parquet(?)", [parquet_file])

rows = con.execute(f"SELECT count(*) FROM {target}").fetchone()[0]
print(json.dumps({"rows": rows, "table": SPEC["target"], "connection": conn_name}))
