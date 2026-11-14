# Loamz Data Python SDK and CLI

Python client library and command-line interface for Loamz Data.

## Installation

```bash
pip install loamz
# Optional extras:
pip install "loamz[arrow,pandas,duckdb]"
pip install "loamz[notebook]"   # IPython and pandas, for the %sql magics
```

## Settings

Everything can be set from the environment, so a program in the Workspace editor or a notebook needs no set-up code:

| Variable | Meaning |
|---|---|
| `LOAMZ_URL` | the server (default `http://127.0.0.1:8020`) |
| `LOAMZ_TOKEN` | a bearer token |
| `LOAMZ_TOKEN_FILE` | a file holding the token, **read again on every request**, so a token the editor renews keeps working |
| `LOAMZ_WORKSPACE` | workspace name or id (default: the first one that is not your own space) |
| `LOAMZ_COMPUTE` | the compute (name or id) that SQL and runs use when none is named; without it the server chooses |

## CLI Usage

```bash
# Authenticate (set LOAMZ_TOKEN or pass --token)
export LOAMZ_TOKEN="$(python deploy/dev/token.py ana)"

# Show current identity and workspaces
loamz whoami

# List catalogs, schemas, or tables
loamz ls
loamz ls nyc
loamz ls nyc.main

# Run a query, on a chosen compute
loamz sql "SELECT count(*) FROM nyc.main.trips"
loamz sql "SELECT * FROM nyc.main.zones LIMIT 5" --json
loamz sql "SELECT count(*) FROM nyc.main.trips" --compute this-machine

# What a table is: columns, owner, size (reads no data, uses no compute)
loamz describe nyc.main.trips

# Compute
loamz compute ls
loamz compute start nyc-warehouse        # serverless, workspace admins

# Run a Python file as a job: a file on this machine, or one in a volume (catalog.schema.volume:path)
loamz run etl/daily.py --compute this-machine --output nyc.main.results --follow
loamz run nyc.main.code:etl/daily.py --output nyc.main.results --python-path common
loamz runs --state failed
loamz logs RUN_ID
loamz cancel RUN_ID

# Schedules
loamz schedule ls
loamz schedule create nightly --cron "0 2 * * *" --sql "SELECT count(*) FROM nyc.main.trips"
loamz schedule create daily-etl --every 3600 --file nyc.main.code:etl/daily.py --compute this-machine --output nyc.main.results
loamz schedule pause|resume|run|rm SCHEDULE_ID
```

`loamz run --follow` waits, prints what the file printed, and exits 1 if the run did not succeed.

## Python SDK

```python
from loamz import Client

# Connect with environment token (LOAMZ_TOKEN)
client = Client("http://127.0.0.1:8020")

# Check identity
me = client.me()
print(f"Logged in as {me.name} ({me.email})")

# Select a workspace
ws = client.workspace("Main")

# Inspect securables
catalogs = ws.catalogs()
tables = ws.tables("nyc", "main")

# Run a SQL statement
rows = ws.sql("SELECT * FROM nyc.main.zones LIMIT 10")
print(rows.columns)
for row in rows:
    print(row)

# Export to Arrow or Pandas
df = rows.to_pandas()
table = rows.to_arrow()

# Compute: choose where statements run
for c in ws.computes():
    print(c.name, c.kind, c.state(int(time.time() * 1000)))
ws.use_compute("this-machine")                    # the default for sql() and run() on this handle
rows = ws.sql("SELECT count(*) FROM nyc.main.trips", compute="nyc-warehouse")

# Run a Python file as a job, wait for it, read what it printed
handle = ws.run("etl/daily.py", compute="this-machine", output="nyc.main.results")
run = handle.result()                              # raises LoamzError if it did not succeed
print(run.stdout)
for r in ws.runs(state="failed", limit=10):
    print(r.id, r.title, r.error)

# Schedules
ws.schedule("nightly", cron="0 2 * * *", sql="SELECT count(*) FROM nyc.main.trips")
ws.schedule("hourly-etl", every=3600, file="nyc.main.code:etl/daily.py", compute="this-machine", output="nyc.main.results")

# What a table is
print(ws.table("nyc.main.trips").describe())

# Direct DuckDB Iceberg integration
handle = ws.table("nyc.main.trips")
con = handle.duckdb()
res = con.execute("SELECT count(*) FROM lz.main.trips").fetchall()
print(res)
```

## Bring data in

```sh
loamz import trips.parquet nyc.main.trips            # a new table from a CSV or Parquet file
loamz import more.csv nyc.main.trips --append        # add rows to a table that exists
```

```python
rows = client.workspace("Main").table("nyc.main.trips").import_file("trips.parquet")
```

The file is read on your machine and written straight to the table's storage with short-lived credentials from the catalog, so
the data does not pass through the server. You need permission to create (or modify) the table. A table with row or column rules
cannot be written this way by someone the rules apply to.

A file that is already in a volume (uploaded from the console, or by a job) is imported on the workspace's own compute instead, with
no local DuckDB:

```sh
loamz import-volume uploads.main.incoming trips.csv nyc.main.trips          # a new table
loamz import-volume uploads.main.incoming more.csv nyc.main.trips --append   # add rows
```

```python
run = client.workspace("Main").import_from_volume("nyc.main.trips", "uploads.main.incoming", "trips.csv")
```

## In a notebook or the Workspace editor

With the environment set, `import loamz` is enough:

```python
import loamz

loamz.workspace.name                       # the workspace
loamz.workspace.use_compute("this-machine")
df = loamz.sql("SELECT * FROM nyc.main.trips LIMIT 10").to_pandas()
loamz.run("etl/daily.py", output="nyc.main.results").result()
```

In a notebook `%load_ext loamz` adds magics (needs `loamz[notebook]`):

```
%loamz_compute this-machine          # attach a compute; with no name, list them
%sql SELECT count(*) FROM nyc.main.trips
%sql --compute nyc-warehouse --into trips SELECT * FROM nyc.main.trips LIMIT 100

%%sql --limit 50
SELECT region, count(*) AS orders
FROM sales.main.orders
GROUP BY region
```

A statement runs on the attached compute and only its rows come back, as a pandas DataFrame (`--into NAME` also keeps it in a
variable).
