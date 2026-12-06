#!/usr/bin/env -S uv run --quiet --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["polars==2.1.0", "pyiceberg[pyarrow]==0.12.0"]
# ///
"""Makes an Iceberg table through a Loamz Data catalog and fills it with a few rows, the way any Iceberg client would: PyIceberg talks to
the catalog and writes with the credentials it vends, Polars holds the rows. `uv` fetches both. The token comes from the environment,
never the command line.

  LZ_TOKEN=… scripts/iceberg_seed.py http://127.0.0.1:8020/api/v1/workspaces/<ws>/iceberg <catalog> <schema.table> '<columns>' < rows.json
  LZ_TOKEN=… scripts/iceberg_seed.py <endpoint> <catalog> <schema.table> - < rows.json        (the table exists: only add the rows)

columns is SQL-like, `id BIGINT, region VARCHAR, at TIMESTAMPTZ`; rows.json is a list of rows, for example [[1,"north",120],[2,"south",80]].
Times are given as text (`2025-03-03 10:00:00+00:00`)."""
import json
import os
import re
import sys

import polars as pl
from pyiceberg.catalog.rest import RestCatalog
from pyiceberg.io.pyarrow import schema_to_pyarrow

TYPES = {
    "BIGINT": pl.Int64, "INT8": pl.Int64, "LONG": pl.Int64,
    "INTEGER": pl.Int32, "INT": pl.Int32, "INT4": pl.Int32, "SMALLINT": pl.Int32, "TINYINT": pl.Int32,
    "DOUBLE": pl.Float64, "FLOAT8": pl.Float64, "FLOAT": pl.Float32, "REAL": pl.Float32, "FLOAT4": pl.Float32,
    "VARCHAR": pl.String, "TEXT": pl.String, "STRING": pl.String,
    "BOOLEAN": pl.Boolean, "BOOL": pl.Boolean,
    "DATE": pl.Date,
    "TIMESTAMP": pl.Datetime("us"), "TIMESTAMPTZ": pl.Datetime("us", "UTC"), "TIMESTAMP WITH TIME ZONE": pl.Datetime("us", "UTC"),
}


def parse(columns):
    """`name TYPE, …` as a Polars schema."""
    schema = {}
    for column in filter(None, (c.strip() for c in re.split(r",(?![^()]*\))", columns))):
        name, kind = column.split(None, 1)
        kind = " ".join(kind.upper().split())
        decimal = re.fullmatch(r"DECIMAL\((\d+),\s*(\d+)\)", kind)
        if decimal:
            schema[name.strip('"')] = pl.Decimal(int(decimal[1]), int(decimal[2]))
        elif kind in TYPES:
            schema[name.strip('"')] = TYPES[kind]
        else:
            sys.exit(f"the type {kind} of {name} is not one this script knows: {', '.join(TYPES)} or DECIMAL(p, s)")
    return pl.Schema(schema)


def frame(rows, schema):
    """The rows with the schema's types: times and decimals arrive as text and are parsed."""
    text = {name: pl.String if dtype.is_temporal() or dtype.is_decimal() else dtype for name, dtype in schema.items()}
    rows = pl.DataFrame(rows, schema=text, orient="row")
    parsed = []
    for name, dtype in schema.items():
        if dtype == pl.Date:
            parsed.append(pl.col(name).str.to_date())
        elif isinstance(dtype, pl.Datetime):
            parsed.append(pl.col(name).str.to_datetime(time_unit="us", time_zone=dtype.time_zone))
        else:
            parsed.append(pl.col(name).cast(dtype))
    return rows.select(parsed)


endpoint, catalog_name, table_name, columns = sys.argv[1:5]
rows = json.load(sys.stdin)
catalog = RestCatalog(catalog_name, uri=endpoint, warehouse=catalog_name, token=os.environ["LZ_TOKEN"])
if columns == "-":
    table = catalog.load_table(table_name)
    schema = pl.from_arrow(schema_to_pyarrow(table.schema(), include_field_ids=False).empty_table()).schema
else:
    schema = parse(columns)
    table = catalog.create_table(table_name, schema=pl.DataFrame(schema=schema).to_arrow(compat_level=pl.CompatLevel.oldest()).schema)
if rows:
    # One append, so one commit to the catalog however many rows there are.
    frame(rows, schema).write_iceberg(table, mode="append")
print(f"{table_name}: {len(rows)} rows")
