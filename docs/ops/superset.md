# Superset (dashboards)

Apache Superset behind Loamz Data's door (proposal 0019). People use it in the console under **Dashboards**; it is on loopback only, and the Data server is its door
(`/superset-ui/` on each workspace's own address `s-<id>.<base>`).

- **Install** (once per machine; the same in `loamz-deploy` `roles/superset`): `uv venv --python 3.12 ~/.cache/loamz/superset-venv`, then install **with Superset's own pins**
  (`requirements/base.txt` of the 6.1.0 tag, without its `superset-core` lines; installing the latest packages breaks it) and the SQL driver from this repo:
  `uv pip install -c pins.txt apache-superset==6.1.0 rich` and `uv pip install -e sdk`. Superset 6.1's own pins are old (Flask 2.3.3, Flask-AppBuilder 5.0.2, SQLAlchemy 1.4):
  that is why it stays in its own environment, on loopback, behind the door.
- **Sign-in:** `deploy/superset/loamz_superset/security.py` believes only the signed header the door sets (`X-Loamz-Identity: person|workspace|seconds|hmac`, key in OpenBao at
  `loamz-data/superset#key`, file for Superset in `LOAMZ_DOOR_KEY_FILE`). Everything else is refused; Superset's own login, user and role pages and API documents are not passed.
- **Isolation:** one Superset for every workspace. A workspace is a database (`loamz-<workspace id>`, made by the Data server when someone opens dashboards: a `loamz://` connection) and a role
  (`loamz:<workspace id>`: Gamma, SQL Lab and dataset creation, plus that one database). People never add databases.
- **Queries as the viewer:** the door also hands Superset the person's five-minute token (`bt_…`), which `DB_CONNECTION_MUTATOR` gives the `loamz://` driver
  (`sdk/src/loamz/sqlalchemy`); each statement goes to the Data server under that person's own rights and row rules. Schemas are shown as `catalog.schema`.
- **Settings** (Data server): `LOAMZ_DATA_SUPERSET_URL` (Superset's address), `LOAMZ_DATA_SUPERSET_DATA_URL` (where Superset reaches the Data server), `LOAMZ_DATA_SUPERSET_KEY_REF`.
  Superset: `SUPERSET_SECRET_KEY`, `SUPERSET_DATABASE_URI` (its own database), `SUPERSET_APP_ROOT=/superset-ui`, `LOAMZ_DOOR_KEY_FILE`; no Redis or Celery (synchronous queries), its alerts off.
- **Dev:** `scripts/lib-superset.sh` (started by `scripts/dev.sh` and the browser test when the venv exists); the first start makes its tables (about a minute) and keeps a copy in `~/.cache/loamz`.
- **Checks:** `scripts/superset-spike.sh` (isolation, 27 checks), the browser test's steps 17 and 18.
- **Upgrading Superset:** change the pins, rerun the spike.
