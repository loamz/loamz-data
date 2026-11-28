# Joins training rows to feature views as of each row's time, with Feast, and writes the result as a table. Written by the server, run by
# compute in the sandbox of a write lease: it has no network, reads the source tables from their mounted folders and reaches the table
# catalog and storage only through the two doors (loamz_doors). Nothing here comes from the person except the values in SPEC, which the
# server has checked.
import json
import os
import sys
from datetime import timedelta, timezone

os.environ.setdefault("HOME", "/tmp")
os.environ["FEAST_USAGE"] = "False"
# Feast has its own pandas, numpy and pyarrow (it needs pandas below 3): they must be found before the image's.
sys.path.insert(0, "/opt/feast")
sys.path.insert(0, "/inputs/job")

import duckdb  # noqa: E402
from feast import Entity, FeatureStore, FeatureView, Field, FileSource, RepoConfig  # noqa: E402
from feast.types import Bool, Float32, Float64, Int32, Int64, String  # noqa: E402
from feast.value_type import ValueType  # noqa: E402
import loamz_doors  # noqa: E402

SPEC = json.loads(bytes.fromhex("__SPEC__").decode())
FIELD = {"int32": Int32, "int64": Int64, "float32": Float32, "float64": Float64, "string": String, "bool": Bool}
KEY = {"int32": ValueType.INT32, "int64": ValueType.INT64, "string": ValueType.STRING}
catalog, schema, table = SPEC["output"].split(".")


def quote(name):
    return '"' + name.replace('"', '""') + '"'


def connect():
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
    con.execute("SET TimeZone = 'UTC'")
    return con


def scan(name):
    folder = os.path.join("/inputs", name)
    meta = os.path.join(folder, "loamz-table.json")
    if not os.path.isfile(meta):
        sys.exit("a source table was not mounted")
    version = json.load(open(meta))["metadata"].split("/")[-1].removesuffix(".metadata.json")
    if "'" in folder or "'" in version:
        sys.exit("a source table's name is not usable")
    return f"iceberg_scan('{folder}', version = '{version}', allow_moved_paths = true)"


reader = connect()
os.makedirs("/workspace/feast", exist_ok=True)
entities, views = {}, []
for i, v in enumerate(SPEC["views"]):
    # An entity is its join key here, so views that call the same key by different names still share it.
    for e in v["entities"]:
        entities.setdefault(e["key"], Entity(name=e["key"], join_keys=[e["key"]], value_type=KEY[e["type"]]))
    path = f"/workspace/feast/view_{i}.parquet"
    columns = [quote(e["key"]) for e in v["entities"]] + [quote(f["name"]) for f in v["features"]]
    ts = quote(v["timestamp"])
    not_null = " AND ".join([f"{ts} IS NOT NULL"] + [f"{quote(e['key'])} IS NOT NULL" for e in v["entities"]])
    reader.execute(
        f"COPY (SELECT {', '.join(columns)}, CAST({ts} AS TIMESTAMPTZ) AS {ts} FROM {scan(v['input'])} WHERE {not_null}) TO '{path}' (FORMAT parquet)"
    )
    views.append(
        FeatureView(
            name=v["name"],
            entities=[entities[e["key"]] for e in v["entities"]],
            schema=[Field(name=f["name"], dtype=FIELD[f["type"]]) for f in v["features"]],
            source=FileSource(path=path, timestamp_field=v["timestamp"]),
            ttl=timedelta(hours=v["ttl_hours"]) if v["ttl_hours"] else timedelta(0),
        )
    )

# Each view has its own set of keys. Ask Feast separately for each distinct (keys, time), then join its answer back to every training row.
# Combining keys from different views in one request can collapse rows belonging to different entities in a view.
ent = SPEC["entities"]
at = f"CAST({quote(ent['timestamp'])} AS TIMESTAMPTZ)"

store = FeatureStore(
    config=RepoConfig(
        project="loamz",
        registry="/workspace/feast/registry.db",
        provider="local",
        offline_store={"type": "file"},
        online_store={"type": "sqlite", "path": "/workspace/feast/online.db"},
        entity_key_serialization_version=3,
    )
)
store.apply(list(entities.values()) + views)
catalog_endpoint, storage_endpoint = loamz_doors.start(SPEC["workspace"])
writer = connect()
writer.execute(
    f"CREATE SECRET door (TYPE s3, KEY_ID 'door', SECRET 'door', ENDPOINT '{storage_endpoint}', URL_STYLE 'path', USE_SSL false, REGION 'auto')"
)
writer.execute(
    f"ATTACH '{catalog}' AS lake (TYPE iceberg, ENDPOINT '{catalog_endpoint}', TOKEN 'door', ACCESS_DELEGATION_MODE 'none')"
)
features, joins = [], []
types = {"int32": "INTEGER", "int64": "BIGINT", "float32": "FLOAT", "float64": "DOUBLE", "string": "VARCHAR", "bool": "BOOLEAN"}
for i, v in enumerate(SPEC["views"]):
    keys = [e["key"] for e in v["entities"]]
    asked = " AND ".join([f"{quote(ent['timestamp'])} IS NOT NULL"] + [f"{quote(k)} IS NOT NULL" for k in keys])
    entity_df = reader.execute(
        f"SELECT DISTINCT {', '.join(quote(k) for k in keys)}, {at} AS event_timestamp FROM {scan(ent['input'])} WHERE {asked}"
    ).fetchdf()
    alias = f"j{i}"
    if len(entity_df):
        refs = [f"{v['name']}:{f['name']}" for f in v["features"]]
        result = store.get_historical_features(entity_df=entity_df, features=refs, full_feature_names=True).to_df()
        writer.register(alias, result)
        on = " AND ".join([f"e.{quote(k)} = {alias}.{quote(k)}" for k in keys] + [f"CAST(e.{quote(ent['timestamp'])} AS TIMESTAMPTZ) = {alias}.event_timestamp"])
        joins.append(f"LEFT JOIN {alias} ON {on}")
    for f in v["features"]:
        name = quote(f"{v['name']}__{f['name']}")
        features.append(f"{alias}.{name}" if len(entity_df) else f"CAST(NULL AS {types[f['type']]}) AS {name}")
rows = f"SELECT e.*, {', '.join(features)} FROM {scan(ent['input'])} e {' '.join(joins)}"
written = writer.execute(f'CREATE TABLE lake."{schema}"."{table}" AS {rows}').fetchone()[0]
print(json.dumps({"rows": written, "table": SPEC["output"]}))
