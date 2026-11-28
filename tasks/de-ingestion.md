# Ingestion, rebuilt for real (branch task/de-ingestion)

Read `tasks/README.md`, `AGENTS.md` (no stand-ins) and `docs/product/stability-plan.md` (lane A, item 1) first. You own this whole feature: server,
runner and console. Follow the 2-minute test rule in `CLAUDE.md`. Worktree `../loamz-data-de-ingestion`.

## Why
People need data from outside: databases and apps. The first version (removed in `c3e06315`) ran against a fake egress and console mocks, so none of
it was proven. Read it with `git show c3e06315^:<path>` for ideas (migration `0301_connections.sql`, `compute/connections/`, `runner/src/egress.rs`,
`ingest_job.py`), but write it again against the real thing. The tool is **dlt** (Apache-2.0); the destination is an Iceberg table made through our
catalog, as `compute/import_job.py` already does for files.

## The one security idea
The sandbox has no network. A job that needs a database is given a Unix socket per **declared connection**; the runner proxies that socket to exactly
that host and port. The password never enters the sandbox: the runner holds it and the proxy speaks the protocol's login itself, or (simpler, accept
it if you prove it) the sandbox receives a one-run credential for a pooler we do not need. Decide, write the decision in the handoff, and attack it in
a test: the sandbox must not reach another host, another port, the runner's own network, or a name that resolves to a private address by DNS
rebinding (resolve once, connect to the address, refuse loopback, link-local and private ranges unless the connection names them in
`allowed_hosts` and an admin said so). Limits: connect timeout, bytes per run, one run's open sockets, and the lease ending closes them all.

## Do (in this order; commit after each)
1. **Connections** (server): table `connections` (migration, next free number above 0203; the removed `0301` is a guide), kinds `postgres` and
   `mysql` first, routes under `/api/v1/workspaces/{ws}/connections` (list, create, change, delete; admin only; a member may list names and kinds).
   The password is written to OpenBao by reference (`webhooks`-style path `connections/<workspace id>/<name>#password`, add the policy path where
   `webhooks/*` is allowed in `../loamz-deploy` and `deploy/dev`); never returned, never logged. Every change audited in one `Uow`. `POST
   /connections/{name}/test` runs a real connect-and-`SELECT 1` job through the egress door and returns the server's version string.
2. **Egress door** (runner): the grant in the lease (`egress: [{name, host, port, kind}]`), the sockets, the checks above. Unit tests for the
   address rules; one gVisor test (`--ignored`, like `tests/gvisor.rs`) that a job reaches its declared Postgres and nothing else.
3. **Ingest** (server + job): `POST /api/v1/workspaces/{ws}/ingest` `{connection, source:{tables:[…]|query}, target:"catalog.schema.table",
   mode:"replace|append|merge", key}` → a run. The job reads with dlt through the socket and writes Parquet that it registers as an Iceberg table
   through the catalog door (needs `create`/`write` on the target: the run's token is narrowed to it, as an import's is). Add a pipeline step kind
   `ingest` (`compute/pipelines/model.rs`). Lineage records source connection → target table.
4. **Console:** Settings gets **Connections** (list, add with a test button that shows the result, rotate password, delete). Jobs' "Bring data in"
   gets a "From a database" path: pick a connection, pick tables (the server's test route can list them), pick the target, mode, run, see the run.
   Follow the design system; no new patterns.
5. **Proof on the real thing:** the dev Postgres container (`127.0.0.1:55434`, user `data`, in `deploy/dev/compose.yml`) is the source. A focused test
   or `scripts/ingest-smoke.py` makes a table in a throwaway database there, ingests it into `nyc.main.…` on your own server (fresh database, free
   port; see how `scripts/e2e-run.sh` starts one), and reads it back with SQL. Another person without a grant gets 404 on the connection and on the
   target. Do not touch the dev stack on 8020.

## Done means
Focused tests (SQLite and Postgres for the routes) and `tests/layering.rs` pass; `pnpm exec tsc --noEmit` and `pnpm test` pass; the smoke is green
and its output, the egress decision, and a table of each console action and its result as ana and bob, are in
`notes/de-ingestion-handoff.md`, with anything you could not check. The lead reviews the egress door line by line before it merges, so keep it
small and in one file. Commit on your branch; do not merge.
