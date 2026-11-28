# Superset (dashboards)

Apache Superset behind Loamz Data's door (proposal 0019). People use it in the console under **Dashboards**; it is on loopback only, and the Data server is its door
(`/superset-ui/` on each workspace's own address `s-<id>.<base>`).

- **Version:** Superset 7.0 (release candidate 3). It is not on PyPI yet, so `scripts/build-superset.sh` builds it from the Apache source release
  (checksum checked, frontend with Node 24+) into `~/.cache/loamz/superset-venv-7`, and keeps the wheels and pins in `~/.cache/loamz/superset-build/dist`
  for the server (`loamz-deploy` `roles/superset`). When 7.0.0 is on PyPI, install that with its pins instead and delete the script.
- **Compute** is not part of the catalog, so it is not the Database dropdown (there is one database: the workspace). SQL Lab's compute picker
  (`deploy/superset/extensions/compute-picker`, a Superset extension: the button beside the explorer's collapse and refresh) stores each person's
  choice on the Data server (`GET`/`PUT /superset-ui/loamz/compute` on the door, table `compute_choices`); every SQL Lab query and chart of theirs runs
  on it, and with none chosen the workspace picks. Extensions are "in development" in Superset 7.0 (`ENABLE_EXTENSIONS`); an editor holds the small
  role `loamz-extensions` to load it.
- **Sign-in:** `deploy/superset/loamz_superset/security.py` believes only the signed header the door sets (`X-Loamz-Identity: person|workspace|seconds|hmac`, key in OpenBao at
  `loamz-data/superset#key`, file for Superset in `LOAMZ_DOOR_KEY_FILE`). Everything else is refused; Superset's own login, user and role pages and API documents are not passed.
- **Isolation and roles:** one Superset for every workspace, with Superset's own standard roles, never edited: a viewer has `Public` (read only);
  analysts and above have `Gamma` and `sql_lab`, plus `loamz-datasets` (make datasets). A workspace is a database (`loamz-<workspace id>`, made by the
  Data server when someone opens dashboards: a `loamz://` connection) and one role that grants only it (`loamz-data:<workspace id>`). A request with no
  identity gets nothing. **Sharing** is Superset's dashboard viewers (dashboard, Edit, properties, Viewers): a Loamz viewer sees only the dashboards
  that name them; analysts and above see the workspace's dashboards without a viewer list, and those they edit or are named on. Their grants on the
  Data server still decide what the charts hold. People never add databases.
- **Queries as the viewer:** the door also hands Superset the person's five-minute token (`bt_…`), which `DB_CONNECTION_MUTATOR` gives the `loamz://` driver
  (`sdk/src/loamz/sqlalchemy`); each statement goes to the Data server under that person's own rights and row rules. Schemas are shown as `catalog.schema`.
- **Settings** (Data server): `LOAMZ_DATA_SUPERSET_URL` (Superset's address), `LOAMZ_DATA_SUPERSET_DATA_URL` (where Superset reaches the Data server), `LOAMZ_DATA_SUPERSET_KEY_REF`.
  Superset: `SUPERSET_SECRET_KEY`, `SUPERSET_DATABASE_URI` (its own database), `SUPERSET_APP_ROOT=/superset-ui`, `LOAMZ_DOOR_KEY_FILE`; no Redis or Celery (synchronous queries), its alerts off.
- **Dev:** `scripts/lib-superset.sh` (started by `scripts/dev.sh` and the browser test when the venv exists); the first start makes its tables (about a minute) and keeps a copy in `~/.cache/loamz`.
- **Checks:** `scripts/superset-spike.sh` (isolation and what each role may not do), the browser test's steps 17 and 18.
- **Upgrading Superset:** change the version in the build script, rerun it and the spike.
