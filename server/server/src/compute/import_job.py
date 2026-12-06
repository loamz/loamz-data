# Brings one file in as an Iceberg table. Written by the server, run by compute in the sandbox of a write lease: it has no network, and
# reaches the table catalog and storage only through the two doors (loamz_doors). Polars reads the file and writes the table's data;
# PyIceberg commits through the catalog. Nothing here comes from the person except the values in SPEC, which the server has checked.
import json
import os
import sys

import polars as pl

sys.path.insert(0, "/inputs/job")
import loamz_doors  # noqa: E402

SPEC = json.loads(bytes.fromhex("__SPEC__").decode())

catalog, schema, table = SPEC["target"].split(".")


def source_paths(source):
    if source.get("fetched"):
        path = "/inputs/fetched/data"
        if not os.path.isfile(path):
            sys.exit("the file was not downloaded")
        return [path]
    relative = source.get("paths") or [source["path"]]
    return [mounted_path(path) for path in relative]


def mounted_path(path):
    # The source volume is mounted under its own name.
    relative = os.path.normpath(path)
    if relative.startswith(("..", "/")):
        sys.exit("the source file's path is not valid")
    found = [
        os.path.join("/inputs", d, relative)
        for d in sorted(os.listdir("/inputs"))
        if d not in ("job", "doors", "fetched") and os.path.isfile(os.path.join("/inputs", d, relative))
    ]
    if len(found) != 1:
        sys.exit(f"the source file was found in {len(found)} places, not one")
    return found[0]


paths = source_paths(SPEC["source"])
# Every file is one source, so a batch lands whole or not at all.
if SPEC["format"] == "csv":
    source = pl.scan_csv(paths, try_parse_dates=True, infer_schema_length=10_000)
else:
    source = pl.scan_parquet(paths)
# Counted first, which reads every file: nothing may fail after the commit.
rows = source.select(pl.len()).collect().item()

lake = loamz_doors.Lake(SPEC["workspace"], catalog)
name = f"{schema}.{table}"
if SPEC["mode"] in ("append", "replace"):
    # The table keeps its columns: the file's must fit them. A replace swaps the rows in one commit.
    target = lake.catalog.load_table(name)
    loamz_doors.fit(source, target).sink_iceberg(
        target, mode="append" if SPEC["mode"] == "append" else "overwrite", storage_options=lake.storage
    )
else:
    lake.create(name, source)
print(json.dumps({"rows": rows, "table": SPEC["target"]}))
