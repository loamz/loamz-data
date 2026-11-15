# Connections and ingest step (server side) (branch task/cx-connections-ingest)

Track: **T-DATA** (work item; suggested hands: Codex). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
Admins keep connections to outside databases and apps; an `ingest` step and route read through them with dlt and write Iceberg tables. The egress door is the lead's; you build to its written interface.

## Read first
`docs/proposals/0020-notebooks-ingestion-lineage.md` (Ingestion), `compute/secrets.rs` (secrets for jobs), `storage/locations/` (credentials and locations: the shape to copy), dlt's documentation.

## You own
`server/server/src/compute/connections/` (new, with `ingest_job.py`). Migration 0301.

## Rules for this kind of task
Server only (Rust, `server/server/src/<area>/<feature>/` as `model.rs` pure, `service.rs`, `store.rs`, `api.rs`), plus the one `.merge` line in `lib.rs`, a migration file `server/server/migrations/<number>_<task>.sql`
(SQLite and PostgreSQL portable subset, see CLAUDE.md), paths appended to `specs/data/v1/openapi.yaml` (the spec test must agree), and focused tests in `server/server/tests/it/<feature>.rs` on SQLite and PostgreSQL
(`both!` macro as in `tests/it/pipelines.rs`). Rules: every change and its audit entry are one `Uow`; a caller who may not see a thing gets 404; rights are checked with `iam::require` / `iam::may` as the person now;
errors are problem+json; no secrets in logs. Do not edit `ai/mlflow/`, `compute/pipelines/door.rs`, `governance/workspaces/ui_session.rs`, `server/runner/`.

## Deliverables (one `- [ ]` each in `notes/cx-connections-ingest-todo.md`)
1. `connections` table and routes (admin only; secret values go to the vault by reference, never returned), `POST /connections/{name}/test` (a job that connects through the egress door and returns server version and table names).
2. Egress interface (written now, implemented by the lead): a job spec field `egress: [{connection: name}]`; the lease carries `egress: [{name, host, port, kind}]` with credentials held by the runner's door; your job script connects to `unix:///egress/<name>.sock` (document the protocol in the hand-off).
3. `POST /ingest` and the pipeline step kind `ingest`: build a job from the request, run dlt with the destination writing parquet files that the job then registers as an Iceberg table through the existing table-write doors.
4. Tests with a fake egress (a local Unix socket server standing in for the door).

## Out of scope
The runner door, the console.

## Done when
With the fake egress a table is created from a fake source.
- `notes/cx-connections-ingest-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
