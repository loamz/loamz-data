"""Superset as Loamz runs it (proposal 0019): loopback only, our security manager, no password sign-in, nothing leaving the machine. The settings that
depend on the place (the secret key, the metadata database) come from the environment."""

import os

from loamz_superset.cache import rate_identity, redis_url, ui_cache
from loamz_superset.security import LoamzSecurityManager
from superset.subjects.types import SubjectType

CUSTOM_SECURITY_MANAGER = LoamzSecurityManager
APP_ICON = "/static/assets/images/superset-logo-horiz.png"
APP_NAME = "Dashboards"
# Light and dark as the console's (web/src/design/tokens.css): its violet is the accent, its greys the surfaces. The console picks the mode.
# Only what differs is said; the rest of Superset's own tokens stay (the page does not start without them).
from superset.config import THEME_DARK as _DARK, THEME_DEFAULT as _LIGHT  # noqa: E402

_BRAND = {
    "brandLogoUrl": APP_ICON,
    "fontFamily": "'Geist Variable', 'Geist', -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif",
    "borderRadius": 8,
    "borderRadiusLG": 12,
    "borderRadiusSM": 6,
}
THEME_DEFAULT = {
    **_LIGHT,
    "token": {
        **_LIGHT["token"],
        **_BRAND,
        "colorPrimary": "#7c3aed",
        "colorLink": "#090a0f",
        "colorBgBase": "#ffffff",
        "colorBgLayout": "#f4f5f8",
        "colorBgContainer": "#ffffff",
        "colorBgElevated": "#ffffff",
        "colorBorder": "#e2e4ea",
        "colorBorderSecondary": "#e2e4ea",
        "colorText": "#090a0f",
        "colorTextSecondary": "#5e6472",
        "colorTextTertiary": "#5e6472",
        "colorTextDescription": "#5e6472",
        "colorTextPlaceholder": "#5e6472",
        "colorTextDisabled": "#5e6472",
    },
    "components": {
        **_LIGHT.get("components", {}),
        "Layout": {"headerBg": "#f4f5f8", "siderBg": "#ebedf2", "bodyBg": "#f4f5f8"},
        "Button": {"colorPrimary": "#f95716", "colorPrimaryHover": "#e04609", "primaryColor": "#090a0f"},
        "Tabs": {"inkBarColor": "#7c3aed", "itemSelectedColor": "#090a0f", "itemActiveColor": "#7c3aed"},
        "Card": {"colorBgContainer": "#ffffff", "colorBorderSecondary": "#e2e4ea"},
        "Table": {"headerBg": "#ebedf2", "rowHoverBg": "#f1f2f7", "borderColor": "#e2e4ea"},
        "Menu": {"itemSelectedColor": "#090a0f", "itemSelectedBg": "rgba(124, 58, 237, 0.12)"},
    },
}
THEME_DARK = {
    **_DARK,
    "token": {
        **_DARK["token"],
        **_BRAND,
        "colorPrimary": "#a177f5",
        "colorLink": "#f5f5f5",
        "colorBgBase": "#171717",
        "colorBgLayout": "#171717",
        "colorBgContainer": "#1f1f1f",
        "colorBgElevated": "#1f1f1f",
        "colorBorder": "#2a2a2a",
        "colorBorderSecondary": "#2a2a2a",
        "colorText": "#f5f5f5",
        "colorTextSecondary": "#9ca3af",
        "colorTextTertiary": "#9ca3af",
        "colorTextDescription": "#9ca3af",
        "colorTextPlaceholder": "#9ca3af",
        "colorTextDisabled": "#9ca3af",
    },
    "components": {
        **_DARK.get("components", {}),
        "Layout": {"headerBg": "#171717", "siderBg": "#1a1a1a", "bodyBg": "#171717"},
        "Button": {"colorPrimary": "#ff8a47", "colorPrimaryHover": "#ff9d64", "primaryColor": "#171717"},
        "Tabs": {"inkBarColor": "#a177f5", "itemSelectedColor": "#f5f5f5", "itemActiveColor": "#a177f5"},
        "Card": {"colorBgContainer": "#1f1f1f", "colorBorderSecondary": "#2a2a2a"},
        "Table": {"headerBg": "#1a1a1a", "rowHoverBg": "#262626", "borderColor": "#2a2a2a"},
        "Menu": {"itemSelectedColor": "#f5f5f5", "itemSelectedBg": "rgba(161, 119, 245, 0.12)"},
    },
}
SECRET_KEY = os.environ["SUPERSET_SECRET_KEY"]
SQLALCHEMY_DATABASE_URI = os.environ["SUPERSET_DATABASE_URI"]
# The door (not Superset) carries the person: every request has the signed header. A session cookie of Superset's own is not used, so the
# CSRF token (bound to it) cannot work; the door's own cookie is SameSite=Strict on its own origin, and the door checks it first.
WTF_CSRF_ENABLED = False
# Frame rules are the door's (`frame-ancestors` for the console only).
TALISMAN_ENABLED = False
FAB_API_SWAGGER_UI = False
ENABLE_PROXY_FIX = True
# Only temporary UI state is cached. A cache hit must never bypass Loamz's current grant and row-policy checks.
CACHE_CONFIG = {"CACHE_TYPE": "NullCache"}
DATA_CACHE_CONFIG = {"CACHE_TYPE": "NullCache"}
RESULTS_BACKEND = None
FILTER_STATE_CACHE_CONFIG = ui_cache("filters")
EXPLORE_FORM_DATA_CACHE_CONFIG = ui_cache("explore")
RATELIMIT_ENABLED = True
RATELIMIT_STORAGE_URI = redis_url(1)
RATELIMIT_STORAGE_OPTIONS = {"socket_connect_timeout": 2, "socket_timeout": 2}
RATELIMIT_KEY_FUNC = rate_identity
RATELIMIT_APPLICATION = "250 per minute;50 per second"
RATELIMIT_KEY_PREFIX = "loamz:superset"
FEATURE_FLAGS = {
    "ALERT_REPORTS": False,
    "GLOBAL_ASYNC_QUERIES": False,
    "CACHE_QUERY_BY_USER": True,
    "ENABLE_TEMPLATE_PROCESSING": False,
    "ENABLE_VIEWERS": True,
    "ENABLE_EXTENSIONS": True,
}
# The Loamz driver reports the run ID before these web-layer deadlines.
SUPERSET_WEBSERVER_TIMEOUT = 105
SQLLAB_TIMEOUT = 105
# Off only for the spike, which uses SQLite files as stand-ins for the workspaces' data.
PREVENT_UNSAFE_DB_CONNECTIONS = not os.environ.get("LOAMZ_SUPERSET_SPIKE")
ROW_LIMIT = 10000
SQL_MAX_ROW = 100000
# Superset's own read-only role for viewers, filled by `superset init`.
PUBLIC_ROLE_LIKE = "Public"
# `Public` is also what Superset would give a request with no identity: give those a role that has nothing instead (it is never made).
AUTH_ROLE_PUBLIC = "loamz-anonymous"
# Sharing a dashboard (Superset's viewers): its properties name the people who may open it, and a viewer needs no database role of Superset's for
# that, because every query still runs on the Data server as the viewer, under their own grants. People are picked one by one, never roles.
VIEWER_PROMISCUOUS_MODE = True
SUBJECTS_RELATED_TYPES = [SubjectType.USER]


def _people_of_my_workspace(query):
    """One Superset serves every workspace: a picker (and any list of users) holds only the people of the asker's own."""
    from flask import g
    from flask_appbuilder.security.sqla.models import Role, User
    from sqlalchemy import false

    mine = [r.name for r in getattr(getattr(g, "user", None), "roles", []) if r.name.startswith("loamz-member:")]
    return query.filter(User.roles.any(Role.name == mine[0])) if mine else query.filter(false())


EXTRA_RELATED_QUERY_FILTERS = {"user": _people_of_my_workspace}
# Our extensions (built by scripts/build-superset.sh): SQL Lab's compute picker. Superset's extensions are still "in development" in 7.0.
EXTENSIONS_PATH = os.environ.get("LOAMZ_SUPERSET_EXTENSIONS")
# Which databases a person may reach is Superset's own check of roles (see loamz_superset.security).


def DB_CONNECTION_MUTATOR(uri, params, username, security_manager, source):  # noqa: N802, ARG001
    """Every connection a request makes is made as that person: the door puts the person's short token on the request (`X-Loamz-Token`), and the
    `loamz://` driver (sdk/src/loamz/sqlalchemy) sends it to the Data server, which runs the statement under that person's own rights. Without a
    request (a scheduled job, a shell) there is no token and the driver refuses."""
    from flask import g

    token = getattr(getattr(g, "user", None), "loamz_token", None)
    log = os.environ.get("LOAMZ_SUPERSET_TOKEN_LOG")
    if log and os.environ.get("LOAMZ_SUPERSET_SPIKE") == "1":  # synthetic tokens in the local upgrade test
        with open(log, "a", encoding="utf-8") as out:
            out.write(f"{username}|{token}\n")
    if uri.get_backend_name() == "loamz":
        params.setdefault("connect_args", {}).update(token=token or "", statement_timeout=90)
    return uri, params


def COMMON_BOOTSTRAP_OVERRIDES_FUNC(data):  # noqa: N802
    """A workspace has exactly one database and the console hides SQL Lab's database picker, so choose that one: without it SQL Lab starts with no database
    and its catalog and schema selectors cannot be opened. Anyone who may use more than one (or none) is left to choose."""
    try:
        from superset import security_manager

        ids = list(security_manager.get_accessible_databases() or [])
    except Exception:  # noqa: BLE001 - no user or no request yet: nothing to choose
        return {}
    if len(ids) != 1:
        return {}
    return {"conf": {**data.get("conf", {}), "SQLLAB_DEFAULT_DBID": ids[0]}}
