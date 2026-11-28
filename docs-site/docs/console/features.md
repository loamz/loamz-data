# Features

A **feature view** names columns of a table that models learn from and are served with. It is under Models in the sidebar. Loamz uses
[Feast](https://feast.dev) 0.68.0 to do the joins; the view is a catalog object (`catalog.schema.name`), so it is granted, audited and traced
like a table.

## Create a feature view

**Create feature view** asks for:

- the schema and a name;
- the source table (you need `SELECT` on it) and its timestamp column: when each row's values were true;
- one or more entity keys, the columns that identify what the row is about (a user, a shop);
- the features, each a column of the source, with an optional description;
- a time to live in hours (empty: no limit). Values older than this are not given out;
- whether it is served online, and if so the connection: a PostgreSQL database of yours (you need `USE CONNECTION` on it).

The definition is data. No Python or Feast file of yours runs on the Loamz server.

## Open a feature view

- **Schema**: the keys, the timestamp and the features, with the owner and the state of the online store beside them.
- **Source**: the table it reads.
- **Materialization history**: the jobs that wrote or read it, with their state and rows. Select one to open its run (your own runs, or any if you administer the workspace).
- **Preview**: type the keys and read the online values, through the same API a model uses.
- **Access**: Reader can see it and read values (`SELECT`), Contributor can also change and materialize it (`MODIFY`), Owner can also manage access.

**Materialize** (views that are online) queues a job on your compute that writes the newest row of each entity into the online store. The job runs
as you, in the sandbox, and reaches your database only through the connection. Schedule it by materializing again when the source has new data;
there is no automatic schedule yet.

## Training data: point-in-time join

`POST /api/v1/workspaces/{ws}/features/historical` joins a table of training rows to one or more views:

```json
{"entity_table": "ml.fs.labels", "timestamp": "seen_at", "views": ["ml.fs.user_stats"], "output": "ml.fs.training"}
```

For each row, each view gives its values as they were at that row's time: the newest source row at or before it, and not older than the view's time
to live. A later value is never used. The result is a new table with every column of the training table and one column `<view>__<feature>` per
feature. Every training row is kept; a row with no matching values has them empty. You need `SELECT` on the training table, on each view and on
each view's source, and `CREATE TABLE` on the output's schema.

## Online values

`POST /api/v1/workspaces/{ws}/features/online` needs `SELECT` on each view:

```json
{"views": ["ml.fs.user_stats"], "entities": [{"user_id": 12}, {"user_id": 13}]}
```

Each answered row has the keys you gave and `<view name>.<feature>` for every feature, such as `ml.fs.user_stats.clicks`; empty when nothing is
stored for those keys or the value is older than the time to live. Up to 8 views and 500 entities in one call. A view with no online store answers
`503`.

## The online store

Loamz creates the schema `loamz_features` with one table, `online`, in the connection's database, and touches nothing else there. It holds keys and
values only. The connection's user needs to create that schema (or you create it and grant it). TLS is required; plain text is accepted only for a
database on the server's own machine (development). Dropping a view, or changing what it stores, removes its rows.

The server reads this store itself, with the connection's password taken by reference from the vault, so the database must be reachable from the
server as well as from your compute, and a private address must be listed in the connection's allowed hosts.

## Limits

- Keys are `int32`, `int64` or `string`; features are those, `float32`, `float64` or `bool`.
- A source table with row or column rules cannot be used (jobs cannot read such tables).
- The jobs read the whole source table into the sandbox: they are meant for tables that fit on one machine.
- The online store's rows are copies: they stay readable to people with `SELECT` on the view until it is materialized again, changed or dropped.
