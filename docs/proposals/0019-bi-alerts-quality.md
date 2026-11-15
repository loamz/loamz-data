# 0019: Dashboards, alerts and data quality

Status: proposed 15 Nov 2026; Dashboards spike done the same day, **go** (result at the end). Owner: the lead (Superset spike and door), Codex (alerts, checks, the SQL driver), Antigravity (pages). Wave A (alerts, checks) and Wave C (Superset).

## Dashboards: Apache Superset

Why: Apache-2.0, custom security manager and row-level security hooks, SQL Lab, mature charts; Metabase's open edition is AGPL with commercial embedding; Lightdash needs dbt.
**Spike first** (Superset has no workspaces): one instance per organization or per workspace? The spike runs two people of two workspaces against one Superset with our security manager mapping a workspace to a Superset role and database, and decides. Risks: Redis and Celery for caching and alerts (we turn Superset's own alerts off), memory (about 1.5 GB), its `Gamma`/`Alpha` model.
- **Driver (Codex, `sdk/` package `loamz-sqlalchemy`):** a SQLAlchemy dialect `loamz://` that sends statements to `POST /api/v1/workspaces/{ws}/sql/statements` with the **viewer's** token (minted by our security manager per request), so every chart is governed by the viewer's own grants and row rules. Read-only; arrow results.
- **Identity (lead):** `deploy/superset/loamz_superset/security.py`, a `SupersetSecurityManager` that trusts only the door's signed token, creates the user on sight with the workspace's role, and refuses everything else; door `s-<id>.<base>/superset/` on the shared framed-tool door.
- **Console:** sidebar gets **Dashboards** (framed Superset, our theme where it allows). Antigravity builds the frame page by copying `AirflowView.tsx`.

## Alerts (Wave A)

An alert is a saved condition on a query, run on a schedule, telling people when it holds. Built on the existing schedule machinery (cadence, owner, rights rechecked at each firing, pause on lost access).
- **Object:** `alerts` table (`id, workspace_id, name, owner, sql, condition, cadence_kind, cadence, notify, state, last_checked_ms, last_state, last_value`), not a catalog kind. `condition`: `{"column":"orders","op":">|>=|<|<=|==|!=|rows_exist|no_rows","value":100}` over the first row of the result.
- **Routes** (`work/alerts/`, Codex): `GET/POST /api/v1/workspaces/{ws}/alerts`, `GET/PUT/DELETE /alerts/{id}`, `POST /alerts/{id}/check` (run now), `PUT /alerts/{id}/pause|resume`, `GET /alerts/{id}/history`. Owner or workspace admin manages; members see their own and those shared (`shared:true`).
- **Notify:** `{"kind":"webhook","ref":"loamz-data/hooks#team"}` (a secret reference, existing webhook path with its private-address checks) or `{"kind":"email","to":["a@x.com"]}` via SMTP settings (`LOAMZ_DATA_SMTP_URL`, secret reference); one notifier module `kernel`-free in `work/alerts/notify.rs` that **jobs, schedules and pipeline failures reuse** (Codex also moves the schedule alert code onto it).
- A firing: runs the statement as the owner on compute like any query (`submit_sql`), evaluates, and notifies on a change of state (ok to triggered), not on every check.

## Data quality (Wave A)

A **pipeline step kind `check`** (added to `compute/pipelines/model.rs` by Codex): `{"id":"no_nulls","kind":"check","sql":"SELECT count(*) AS bad FROM c.s.t WHERE id IS NULL","expect":{"column":"bad","op":"==","value":0},"on_fail":"fail|warn"}`.
It runs as the owner like a `sql` step; a failing check fails the step (or warns, and the run still succeeds) and records `quality_results(pipeline_id, step, run_key, passed, value, at_ms)`. A table's page gets a **Quality** tab (latest results of checks that name it, trend); an alert can watch a check.

## Console (Antigravity)

**Alerts** (a tab beside Queries in the SQL area, or its own sidebar item under SQL): list (name, state dot, last checked, schedule, owner), create from a saved query or SQL with a condition builder and notify choices, history. **Quality** tab on tables. **Dashboards** frame page (Wave C).

## Spike result, Dashboards (15 Nov 2026): go

`scripts/superset-spike.sh` runs Apache Superset 6.1.0 behind `deploy/superset/loamz_superset/security.py` with two workspaces (each its own database, dataset, chart and published dashboard) and two people. All 24 checks hold:
- **One Superset for every workspace is enough** (decision: not one per workspace or organization). A workspace is a **database** (`loamz-<workspace id>`) and a **role** (`loamz:<workspace id>`: what Gamma and SQL Lab give, plus `database_access` on that one database). Superset's own rules then isolate: a person lists only their workspace's databases, datasets, charts and dashboards, cannot open another's by id, and SQL Lab answers "database not found" for another workspace's database. People can make charts and dashboards on their own data; they cannot add databases or datasets on another's, and cannot reach the user and role APIs. Databases are made by the Data server, never by people.
- **Identity:** the door signs `X-Loamz-Identity: person|workspace|seconds|hmac` per request; `request_loader` trusts only that. No header, a forged one or an old one is no way in. The person and the role are made on first sight, in a **session of their own**: Superset's `add_user`/`add_role` fail inside a request ("this transaction is closed").
- **Per-person connection:** the door also sends `X-Loamz-Token` (the person's short token for the Data server). `request_loader` keeps it on the user object, and `DB_CONNECTION_MUTATOR` hands it to the connection (SQL Lab runs a statement in a thread where the request is gone but the user is not). The `loamz://` driver (`cx-sqlalchemy-driver`) sends it to the Data server, so every chart is the viewer's own query.
- **Frame and prefix:** `SUPERSET_APP_ROOT=/superset` works behind the door; with Talisman off Superset sets no frame-blocking header, so the door's `frame-ancestors` is the only rule. CSRF is off (it needs Superset's own session cookie, which the door does not keep; the door's cookie is `SameSite=Strict` on its own origin).
- **Cost:** about 270 MiB after the checks, **no Redis and no Celery** (synchronous queries; its own alerts and reports are off). Metadata: its own Postgres database in production (SQLite in the spike).

Findings that change the build:
- **Superset's stack is old: its own pin file for 6.1.0 requires Flask 2.3.3, Flask-AppBuilder 5.0.2 and SQLAlchemy 1.4.54.** Installing the latest packages breaks it (Flask-Caching 2.5.1 is incompatible), so it is installed **with its own constraints** (`requirements/base.txt` of the tag, minus the local `superset-core` lines). Mitigations: its own virtualenv, loopback only, every request through the door, no password login, no uploads; watch Superset releases for a Flask 3 base before the first customer.
- Dataset names (`table_name`) were unique across the whole metadata database in the spike's SQLite, so the Data server names datasets `<catalog>_<schema>_<table>` and checks this against Postgres in the build.
- The door must remove any `X-Loamz-*` header from the browser's request and put its own.

Next: the `loamz://` dialect, the Data-side token for Superset (a short signed identity the Data API accepts only for statements and catalog reads), the door on the shared framed-tool door (`s-<id>` origin), provisioning of databases, datasets and roles by the Data server, the deploy role, and the console frame page.
