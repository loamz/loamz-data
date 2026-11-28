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
- **Sign-in:** `deploy/superset/loamz_superset/security.py` believes only the signed header the door sets (`X-Loamz-Identity: person|workspace|tier|seconds|name|email|hmac`, key in OpenBao at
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
  Superset uses `SUPERSET_SECRET_KEY`, `SUPERSET_DATABASE_URI`, `SUPERSET_APP_ROOT=/superset-ui`, and `LOAMZ_DOOR_KEY_FILE`.
  Use `LOAMZ_SUPERSET_REDIS_PASSWORD_FILE` and `LOAMZ_SUPERSET_REDIS_PORT` for the dedicated loopback Redis instance. Its password comes from a protected file.
  Redis keeps temporary dashboard filter and Explore form state for one hour. Keys include the signed workspace, person and role. Redis also holds shared rate-limit counters keyed by signed identity.
  Chart rows, SQL Lab results and governed schema listings are fetched as the viewer. Superset's own query keys include identity and its row filters, but it cannot check the current Loamz data policy on a cache hit, so governed result caching is disabled. [Superset cache settings](https://superset.apache.org/docs/configuration/cache/)
- **Long queries:** Superset waits up to 90 seconds for Loamz, with a 105-second SQL Lab/web limit and a 120-second door limit. A submitted query can continue on Loamz and SQL Lab names the run to follow in **Runs**. The viewer token lasts five minutes and the door stops reusing it after three. Celery and Superset reports are off because the background worker has no safe viewer credential.
- **Dev:** `scripts/lib-superset.sh` (started by `scripts/dev.sh` and the browser test when the venv exists); the first start makes its tables (about a minute) and keeps a copy in `~/.cache/loamz`.
- **Upgrading Superset:** build the candidate with `scripts/build-superset.sh <version>`, then run `timeout 120 scripts/superset-spike.sh` and `timeout 120 scripts/superset-cache-smoke.py`. The spike is headless and any failed check exits nonzero. The cache smoke uses the real Data door and runner in separate local instances and checks same-workspace row filtering, Redis filter state and repeat imports.
- **Dashboards as code:** run `scripts/superset-dashboards.py` in the Superset venv with `PYTHONPATH=deploy/superset`, `--workspace <id>` and `--door-key-file <file>`. Use `export <bundle.zip> <dashboard-id> ...` or `import <bundle.zip>`. This is a deployment operator command against the loopback Superset API. Only reviewed bundles for the already-provisioned workspace database can be restored. Keep the database UUID when restoring metadata. Dashboard UUIDs make repeat imports idempotent. Existing database, chart and dataset definitions are preserved. Use a new asset UUID to include a changed chart or dataset in a restore. [Superset asset import and export](https://superset.apache.org/docs/configuration/importing-exporting-datasources/)
