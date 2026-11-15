"""Superset as Loamz runs it (proposal 0019): loopback only, our security manager, no password sign-in, nothing leaving the machine. The settings that
depend on the place (the secret key, the metadata database) come from the environment."""

import os

from loamz_superset.security import LoamzSecurityManager

CUSTOM_SECURITY_MANAGER = LoamzSecurityManager
APP_ICON = "/superset-ui/static/assets/images/superset-logo-horiz.png"
APP_NAME = "Dashboards"
SECRET_KEY = os.environ["SUPERSET_SECRET_KEY"]
SQLALCHEMY_DATABASE_URI = os.environ["SUPERSET_DATABASE_URI"]
# The door (not Superset) carries the person: every request has the signed header. A session cookie of Superset's own is not used, so the
# CSRF token (bound to it) cannot work; the door's own cookie is SameSite=Strict on its own origin, and the door checks it first.
WTF_CSRF_ENABLED = False
# Frame rules are the door's (`frame-ancestors` for the console only).
TALISMAN_ENABLED = False
FAB_API_SWAGGER_UI = False
ENABLE_PROXY_FIX = True
# Synchronous queries only: no Celery, no Redis. Alerts and reports are off (alerts are Loamz's, proposal 0019).
FEATURE_FLAGS = {"ALERT_REPORTS": False, "ENABLE_TEMPLATE_PROCESSING": False}
SQLLAB_ASYNC_TIME_LIMIT_SEC = 300
# Off only for the spike, which uses SQLite files as stand-ins for the workspaces' data.
PREVENT_UNSAFE_DB_CONNECTIONS = not os.environ.get("LOAMZ_SUPERSET_SPIKE")
ROW_LIMIT = 10000
SQL_MAX_ROW = 100000
# Which databases a person may reach is Superset's own check of roles (see loamz_superset.security).


def DB_CONNECTION_MUTATOR(uri, params, username, security_manager, source):  # noqa: N802, ARG001
    """Every connection a request makes is made as that person: the door puts the person's short token on the request (`X-Loamz-Token`), and the
    `loamz://` driver (sdk/src/loamz/sqlalchemy) sends it to the Data server, which runs the statement under that person's own rights. Without a
    request (a scheduled job, a shell) there is no token and the driver refuses."""
    from flask import g

    token = getattr(getattr(g, "user", None), "loamz_token", None)
    log = os.environ.get("LOAMZ_SUPERSET_TOKEN_LOG")
    if log:  # the spike records what the driver would be given
        with open(log, "a", encoding="utf-8") as out:
            out.write(f"{username}|{token}\n")
    if token and uri.get_backend_name() == "loamz":
        params.setdefault("connect_args", {})["token"] = token
    return uri, params
