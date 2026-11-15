# SQLAlchemy driver for Loamz SQL (branch task/cx-sqlalchemy-driver)

Track: **T-BI** (work item; suggested hands: Codex). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
A `loamz://` SQLAlchemy dialect (Python, in `sdk/`) so BI tools and notebooks run governed SQL as the person.

## Read first
`docs/proposals/0019-bi-alerts-quality.md` (Dashboards: Driver), `sdk/src/loamz/client.py`, `sdk/src/loamz/__init__.py`, SQLAlchemy 2.x dialect docs, DB-API 2.0.

## You own
`sdk/src/loamz/sqlalchemy/` (new package inside the existing `loamz` distribution as an optional extra `loamz[sqlalchemy]`), `sdk/tests/`.

## Rules for this kind of task
Python 3.12 typed code, no `Any`, `ruff` and `mypy` clean as the SDK already is (see `sdk/pyproject.toml`).

## Deliverables (one `- [ ]` each in `notes/cx-sqlalchemy-driver-todo.md`)
1. DB-API connection and cursor over `POST /sql/statements` (with `wait_s`, paging via the result link, Arrow decoding to Python values), parameters bound client-side for the portable subset, `description`, `fetchmany`.
2. Dialect `loamz+https://<host>/<workspace>` with the token from `LOAMZ_TOKEN` or the URL password; reflection through `GET /securables` (catalogs, schemas, tables, columns).
3. Works in Superset (document the connection string) and with `pandas.read_sql`.
4. Tests against a fake HTTP server.

## Out of scope
Superset itself.

## Done when
`pandas.read_sql` works against a dev server; a table the person cannot read is not reflected.
- `notes/cx-sqlalchemy-driver-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
