# Joins training rows to feature views as of each row's time, with Feast, and writes the result as a table. Written by the server, run by
# compute in the sandbox of a write lease: it has no network, reads the source tables from their mounted folders and reaches the table
# catalog and storage only through the two doors (loamz_doors). Nothing here comes from the person except the values in SPEC, which the
# server has checked.
import json
import os
import sys
from datetime import timedelta

os.environ.setdefault("HOME", "/tmp")
os.environ["FEAST_USAGE"] = "False"
# Feast has its own pandas, numpy and pyarrow (it needs pandas below 3): they must be found before the image's.
sys.path.insert(0, "/opt/feast")
sys.path.insert(0, "/inputs/job")

import polars as pl  # noqa: E402
from feast import Entity, FeatureStore, FeatureView, Field, FileSource, RepoConfig  # noqa: E402
from feast.types import Bool, Float32, Float64, Int32, Int64, String  # noqa: E402
from feast.value_type import ValueType  # noqa: E402
import loamz_doors  # noqa: E402

SPEC = json.loads(bytes.fromhex("__SPEC__").decode())
FIELD = {"int32": Int32, "int64": Int64, "float32": Float32, "float64": Float64, "string": String, "bool": Bool}
KEY = {"int32": ValueType.INT32, "int64": ValueType.INT64, "string": ValueType.STRING}
TYPE = {"int32": pl.Int32, "int64": pl.Int64, "float32": pl.Float32, "float64": pl.Float64, "string": pl.String, "bool": pl.Boolean}
AT = "__loamz_at"
catalog, schema, table = SPEC["output"].split(".")


def read(name, columns=None):
    """The rows of a source table the runner copied in, as a DataFrame: all its columns, or `columns` in that order."""
    folder = os.path.join("/inputs", name)
    if not os.path.isfile(os.path.join(folder, "loamz-table.json")):
        sys.exit("a source table was not mounted")
    source = loamz_doors.table_copy(folder)
    frame = pl.from_arrow((source.scan(selected_fields=tuple(columns)) if columns else source.scan()).to_arrow())
    return frame.select(columns) if columns else frame


def utc(column, dtype):
    """A time column as a UTC timestamp: a time without a zone is taken to be UTC already."""
    if isinstance(dtype, pl.Datetime):
        return column.dt.replace_time_zone("UTC") if dtype.time_zone is None else column.dt.convert_time_zone("UTC")
    if dtype == pl.Date:
        return column.cast(pl.Datetime("us")).dt.replace_time_zone("UTC")
    return column.cast(pl.String).str.to_datetime(time_unit="us", time_zone="UTC")


os.makedirs("/workspace/feast", exist_ok=True)
entities, views = {}, []
for i, v in enumerate(SPEC["views"]):
    # An entity is its join key here, so views that call the same key by different names still share it.
    for e in v["entities"]:
        entities.setdefault(e["key"], Entity(name=e["key"], join_keys=[e["key"]], value_type=KEY[e["type"]]))
    path = f"/workspace/feast/view_{i}.parquet"
    keys, ts = [e["key"] for e in v["entities"]], v["timestamp"]
    frame = read(v["input"], keys + [f["name"] for f in v["features"]] + [ts])
    frame.filter([pl.col(c).is_not_null() for c in [ts, *keys]]).with_columns(utc(pl.col(ts), frame.schema[ts]).alias(ts)).write_parquet(path)
    views.append(
        FeatureView(
            name=v["name"],
            entities=[entities[e["key"]] for e in v["entities"]],
            schema=[Field(name=f["name"], dtype=FIELD[f["type"]]) for f in v["features"]],
            source=FileSource(path=path, timestamp_field=ts),
            ttl=timedelta(hours=v["ttl_hours"]) if v["ttl_hours"] else timedelta(0),
        )
    )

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

# Each view has its own set of keys. Ask Feast separately for each distinct (keys, time), then join its answer back to every training row.
# Combining keys from different views in one request can collapse rows belonging to different entities in a view.
ent = SPEC["entities"]
training = read(ent["input"])
rows = training.with_columns(utc(pl.col(ent["timestamp"]), training.schema[ent["timestamp"]]).alias(AT))
for v in SPEC["views"]:
    keys = [e["key"] for e in v["entities"]]
    names = [f"{v['name']}__{f['name']}" for f in v["features"]]
    types = [TYPE[f["type"]] for f in v["features"]]
    asked = rows.filter([pl.col(c).is_not_null() for c in [AT, *keys]]).select(*keys, pl.col(AT).alias("event_timestamp")).unique()
    if not asked.height:
        rows = rows.with_columns(pl.lit(None, dtype).alias(name) for name, dtype in zip(names, types))
        continue
    refs = [f"{v['name']}:{f['name']}" for f in v["features"]]
    answer = pl.from_pandas(store.get_historical_features(entity_df=asked.to_pandas(), features=refs, full_feature_names=True).to_df())
    answer = answer.select(
        *(pl.col(k).cast(rows.schema[k]) for k in keys),
        pl.col("event_timestamp").cast(pl.Datetime("us", "UTC")).alias(AT),
        *(pl.col(name).cast(dtype) for name, dtype in zip(names, types)),
    )
    rows = rows.join(answer, on=[*keys, AT], how="left")
written = loamz_doors.Lake(SPEC["workspace"], catalog).create(f"{schema}.{table}", rows.drop(AT))
print(json.dumps({"rows": written, "table": SPEC["output"]}))
