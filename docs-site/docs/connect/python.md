# Python SDK and CLI

The `loamz` Python package provides programmatic access to Loamz Data catalogs, SQL execution on Polars Nanook, and Iceberg table handles.

---

## Installation

```bash
pip install loamz

# With optional dependencies for Arrow and Pandas:
pip install "loamz[arrow,pandas]"
```

---

## Authentication

Set your token via the `LOAMZ_TOKEN` environment variable or provide it explicitly when creating the client:

```bash
export LOAMZ_TOKEN="eyJhbGciOi..."
```

Everything can come from the environment, which is how the Workspace editor sets up a program:

| Variable | Meaning |
|---|---|
| `LOAMZ_URL` | the server (default `http://127.0.0.1:8020`) |
| `LOAMZ_TOKEN` | a bearer token |
| `LOAMZ_TOKEN_FILE` | a file holding the token, read again on every request, so a renewed token keeps working |
| `LOAMZ_WORKSPACE` | workspace name or id (default: the first that is not your own space) |
| `LOAMZ_COMPUTE` | the compute SQL and runs use when none is named; without it the server chooses |

---

## Python SDK Usage

```python
from loamz import Client

# Initialize client (defaults to LOAMZ_URL or http://127.0.0.1:8020)
client = Client("http://127.0.0.1:8020")

# Inspect identity
me = client.me()
print(f"Signed in as {me.name} ({me.email})")

# Select a workspace by name or ID
ws = client.workspace("Main")

# List catalogs and tables
catalogs = ws.catalogs()
tables = ws.tables("nyc", "main")
print(f"Tables in nyc.main: {[t.name for t in tables]}")

# Execute a query and fetch rows
rows = ws.sql("SELECT count(*) FROM nyc.main.trips")
print(f"Columns: {rows.columns}")
print(f"Result: {rows.rows[0][0]:,} trips")

# Export rows to Pandas or PyArrow
df = rows.to_pandas()
arrow_tbl = rows.to_arrow()

# Direct Polars scan with vended Iceberg credentials
import polars as pl
from pyiceberg.catalog import load_catalog
from polars.io.iceberg import IcebergCatalogConfig

cat = load_catalog("loamz", type="rest", uri="<server>/api/v1/workspaces/<workspace-id>/iceberg",
                   warehouse="nyc", token="<token>")
trips = pl.scan_iceberg("main.trips", catalog=IcebergCatalogConfig.from_catalog(cat))
print(pl.sql("SELECT avg(fare) FROM trips").collect().item())
```

---

## Compute and runs

```python
# Where statements run
for c in ws.computes():
    print(c.name, c.kind, c.state())               # this-machine agent running, nyc-machine agent offline
ws.use_compute("this-machine")                     # the default for sql() and run()
rows = ws.sql("SELECT count(*) FROM nyc.main.trips", compute="nyc-machine")

# A Python file as a job: a file on this machine, or one in a volume ("catalog.schema.volume:path")
handle = ws.run("etl/daily.py", output="nyc.main.results")
run = handle.result()           # waits; raises LoamzError if the run did not succeed
print(run.stdout)
handle.logs()                   # (stdout, stderr)
handle.cancel()

ws.runs(state="failed", limit=10)

# What a table is, without reading data or using compute
print(ws.table("nyc.main.trips").describe())
```

## In a notebook

With the environment set, `import loamz` needs no set-up:

```python
import loamz
loamz.workspace.use_compute("this-machine")
df = loamz.sql("SELECT * FROM nyc.main.trips LIMIT 10").to_pandas()
```

`%load_ext loamz` (with `pip install "loamz[notebook]"`) adds the magics `%sql`, `%%sql` and `%loamz_compute`:

```
%loamz_compute this-machine
%sql SELECT count(*) FROM nyc.main.trips
%%sql --into trips --limit 100
SELECT * FROM nyc.main.trips
```

A statement runs on the attached compute and only its rows come back, as a pandas DataFrame.

---

## Command-Line Tool (`loamz`)

The package includes a command-line utility for shell scripting:

```bash
# Check current identity
loamz whoami

# List catalogs
loamz ls

# List tables in a catalog and schema
loamz ls nyc.main

# What a table is: columns, owner, size
loamz describe nyc.main.trips

# Run a query (on a chosen compute) and output tabular results
loamz sql "SELECT count(*) FROM nyc.main.trips"
loamz sql "SELECT count(*) FROM nyc.main.trips" --compute this-machine

# Output structured JSON for piping into jq
loamz sql "SELECT * FROM nyc.main.zones LIMIT 5" --json

# Compute
loamz compute ls

# Run a Python file as a job and wait for it (exit code 1 if it fails)
loamz run etl/daily.py --compute this-machine --output nyc.main.results --follow
loamz runs --state failed
loamz logs RUN_ID
loamz cancel RUN_ID

```
