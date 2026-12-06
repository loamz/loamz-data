# Writes a feature view's newest values into its online store. Written by the server, run by compute in a sandbox with no network: it reads
# the source table from its mounted folder and reaches the customer's PostgreSQL only through the runner's egress door (the password is the
# door's, never here). Feast chooses what to write (the newest row per entity in the window); the one thing this file adds is where the
# rows go: a table `loamz_features.online` of keys and values, which the server created and reads. Nothing here comes from the person
# except the values in SPEC, which the server has checked.
import json
import os
import sys
from datetime import datetime, timedelta, timezone

os.environ.setdefault("HOME", "/tmp")
os.environ["FEAST_USAGE"] = "False"
# Feast has its own pandas, numpy and pyarrow (it needs pandas below 3): they must be found before the image's.
sys.path.insert(0, "/opt/feast")
sys.path.insert(0, "/inputs/job")

import polars as pl  # noqa: E402
import psycopg2  # noqa: E402
from psycopg2.extras import execute_values  # noqa: E402
from feast import Entity, FeatureStore, FeatureView, Field, FileSource, RepoConfig  # noqa: E402
from feast.infra.online_stores.online_store import OnlineStore  # noqa: E402
from feast.repo_config import FeastConfigBaseModel  # noqa: E402
from feast.type_map import feast_value_type_to_python_type  # noqa: E402
from feast.types import Bool, Float32, Float64, Int32, Int64, String  # noqa: E402
from feast.value_type import ValueType  # noqa: E402
import loamz_doors  # noqa: E402

SPEC = json.loads(bytes.fromhex("__SPEC__").decode())
VIEW = SPEC["view"]
UTC = timezone.utc
FIELD = {"int32": Int32, "int64": Int64, "float32": Float32, "float64": Float64, "string": String, "bool": Bool}
KEY = {"int32": ValueType.INT32, "int64": ValueType.INT64, "string": ValueType.STRING}
WRITTEN = {"rows": 0}


def clean(value):
    # NaN is not JSON; a missing value is stored as null.
    if isinstance(value, float) and value != value:
        return None
    return value


def connect():
    host, port = loamz_doors.egress(SPEC["connection"])
    return psycopg2.connect(
        host=host, port=port, dbname=SPEC["database"] or "postgres", user=SPEC["username"] or "loamz", password="door", sslmode="disable"
    )


class LoamzOnlineStoreConfig(FeastConfigBaseModel):
    type: str = "__main__.LoamzOnlineStore"


class LoamzOnlineStore(OnlineStore):
    """Feast's online store, writing keys and values to `loamz_features.online`. It never reads: the server does."""

    def online_write_batch(self, config, table, data, progress=None):
        rows = []
        for entity_key, values, event_ts, _created in data:
            # Feast orders the keys by name; the store's key is in the definition's order, as the server reads it.
            named = dict(zip(entity_key.join_keys, (clean(feast_value_type_to_python_type(v)) for v in entity_key.entity_values)))
            keys = [named[e["key"]] for e in VIEW["entities"]]
            event_ms = int(event_ts.replace(tzinfo=event_ts.tzinfo or UTC).timestamp() * 1000)
            vals = {name: clean(feast_value_type_to_python_type(v)) for name, v in values.items()}
            rows.append(
                (
                    VIEW["id"],
                    json.dumps(keys, separators=(",", ":"), ensure_ascii=False),
                    json.dumps(vals, separators=(",", ":"), ensure_ascii=False),
                    event_ms,
                    int(datetime.now(UTC).timestamp() * 1000),
                )
            )
        with connect() as conn, conn.cursor() as cur:
            # A late run over an older window never replaces a newer value.
            execute_values(
                cur,
                "INSERT INTO loamz_features.online (view_id, entity_key, vals, event_ms, written_ms) VALUES %s "
                "ON CONFLICT (view_id, entity_key) DO UPDATE SET vals = EXCLUDED.vals, event_ms = EXCLUDED.event_ms, "
                "written_ms = EXCLUDED.written_ms WHERE loamz_features.online.event_ms <= EXCLUDED.event_ms",
                rows,
            )
        WRITTEN["rows"] += len(rows)
        if progress:
            progress(len(data))

    def online_read(self, config, table, entity_keys, requested_features=None):
        raise NotImplementedError("the server reads the online store")

    def update(self, config, tables_to_delete, tables_to_keep, entities_to_delete, entities_to_keep, partial):
        pass

    def teardown(self, config, tables, entities):
        pass


def table_folder(name):
    folder = os.path.join("/inputs", name)
    if not os.path.isfile(os.path.join(folder, "loamz-table.json")):
        sys.exit("the source table was not mounted")
    return folder


def utc(column, dtype):
    """A time column as a UTC timestamp: a time without a zone is taken to be UTC already."""
    if isinstance(dtype, pl.Datetime):
        return column.dt.replace_time_zone("UTC") if dtype.time_zone is None else column.dt.convert_time_zone("UTC")
    if dtype == pl.Date:
        return column.cast(pl.Datetime("us")).dt.replace_time_zone("UTC")
    return column.cast(pl.String).str.to_datetime(time_unit="us", time_zone="UTC")


def export_source(folder, path):
    """Copies the columns the view needs from the source table into one Parquet file, with the timestamp as UTC."""
    keys = [e["key"] for e in VIEW["entities"]]
    ts = VIEW["timestamp"]
    columns = keys + [f["name"] for f in VIEW["features"]] + [ts]
    frame = pl.from_arrow(loamz_doors.table_copy(folder).scan(selected_fields=tuple(columns)).to_arrow()).select(columns)
    stamp = utc(pl.col(ts), frame.schema[ts])
    wanted = [pl.col(c).is_not_null() for c in [ts, *keys]]
    if SPEC["start_ms"] is not None:
        wanted.append(stamp >= datetime.fromtimestamp(SPEC["start_ms"] / 1000, UTC))
    if SPEC["end_ms"] is not None:
        wanted.append(stamp < datetime.fromtimestamp(SPEC["end_ms"] / 1000, UTC))
    frame = frame.filter(wanted).with_columns(stamp.alias(ts))
    frame.write_parquet(path)
    return frame.height


os.makedirs("/workspace/feast", exist_ok=True)
source_path = "/workspace/feast/source.parquet"
available = export_source(table_folder(SPEC["input"]), source_path)

entities = [Entity(name=e["name"], join_keys=[e["key"]], value_type=KEY[e["type"]]) for e in VIEW["entities"]]
view = FeatureView(
    name=VIEW["name"],
    entities=entities,
    schema=[Field(name=f["name"], dtype=FIELD[f["type"]]) for f in VIEW["features"]],
    source=FileSource(path=source_path, timestamp_field=VIEW["timestamp"]),
    ttl=timedelta(hours=VIEW["ttl_hours"]) if VIEW["ttl_hours"] else timedelta(0),
)
store = FeatureStore(
    config=RepoConfig(
        project="loamz",
        registry="/workspace/feast/registry.db",
        provider="local",
        offline_store={"type": "file"},
        online_store=LoamzOnlineStoreConfig(),
        entity_key_serialization_version=3,
    )
)
store.apply(entities + [view])
start = datetime.fromtimestamp(SPEC["start_ms"] / 1000, UTC) if SPEC["start_ms"] is not None else datetime(1970, 1, 2, tzinfo=UTC)
end = datetime.fromtimestamp(SPEC["end_ms"] / 1000, UTC) if SPEC["end_ms"] is not None else datetime.now(UTC)
store.materialize(start_date=start, end_date=end)
print(json.dumps({"rows": WRITTEN["rows"], "source_rows": available, "view": VIEW["name"]}))
