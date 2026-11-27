"""Superset's sign-in and access, from what the Loamz door says (proposal 0019).

Superset runs behind the Data server's door, on a private address. For each request the door puts one header,
`X-Loamz-Identity: <person>|<workspace>|<tier>|<unix seconds>|<hmac-sha256 hex>`, signed with a key only the door and this process know (the file named by
`LOAMZ_DOOR_KEY_FILE`). This manager accepts that header and nothing else: no password form, no cookie of Superset's own. A person is made on first
sight, in the one role of their workspace and tier: an `editor` (analysts, engineers, admins) has `loamz:<workspace>`: what Gamma and SQL Lab give;
a `viewer` has `loamz:<workspace>:viewer`: dashboards and the charts in them, read only, no SQL Lab. Both have access to the one database that is the
workspace's own (`loamz-<workspace>`). Superset's rules then do the isolation: a dataset, chart or dashboard is listed only where the person can
reach its database, and SQL Lab runs only against databases they can reach. Databases, datasets and connection settings are made by the Data
server, never by people (Gamma cannot).
"""

from __future__ import annotations

import hashlib
import hmac
import os
import re
import secrets
import time
from pathlib import Path
from typing import TYPE_CHECKING, Any

import logging

from superset.security import SupersetSecurityManager

logger = logging.getLogger(__name__)

if TYPE_CHECKING:
    from flask import Request

HEADER = "X-Loamz-Identity"
SERVICE_PERSON = "loamz-data"
SERVICE_WORKSPACE = "_service"
# What a person may do with datasets beyond Gamma: make them on their workspace's own database (the role has no other database).
_EXTRA = (("can_write", "Dataset"), ("can_duplicate", "Dataset"), ("can_get_or_create_dataset", "Dataset"))
TIERS = ("viewer", "editor")
# What a viewer may do: Gamma's reading of dashboards and charts, and what a dashboard page itself needs (filters, permalinks, drill-down), and
# nothing that writes a chart, a dashboard or a dataset, runs SQL, exports, or opens the chart editor.
_VIEWER = frozenset(
    {
        ("can_dashboard", "Superset"), ("can_dashboard_permalink", "Superset"), ("can_explore_json", "Superset"), ("can_slice", "Superset"),
        ("can_fetch_datasource_metadata", "Superset"), ("can_log", "Superset"), ("can_language_pack", "Superset"),
        ("can_share_dashboard", "Superset"), ("can_share_chart", "Superset"), ("can_get", "Datasource"), ("can_external_metadata", "Datasource"),
        ("can_external_metadata_by_name", "Datasource"), ("can_time_range", "Api"), ("can_query", "Api"), ("can_query_form_data", "Api"),
        ("can_get_drill_info", "Dataset"), ("can_drill", "Dashboard"), ("can_view_chart_as_table", "Dashboard"), ("can_recent_activity", "Log"),
        ("can_userinfo", "UserDBModelView"), ("can_get", "MenuApi"), ("menu_access", "Dashboards"), ("menu_access", "Home"),
        ("can_write", "DashboardFilterStateRestApi"), ("can_write", "DashboardPermalinkRestApi"), ("can_write", "ExplorePermalinkRestApi"),
        ("can_write", "ExploreFormDataRestApi"),
    }
)
WINDOW_SECONDS = 120
_SAFE = re.compile(r"^[A-Za-z0-9_.:@-]{1,64}$")


def _key() -> bytes:
    path = os.environ.get("LOAMZ_DOOR_KEY_FILE")
    if not path:
        raise RuntimeError("LOAMZ_DOOR_KEY_FILE must name the file holding the door's key")
    key = Path(path).read_text(encoding="utf-8").strip().encode()
    if len(key) < 16:
        raise RuntimeError("the door's key is too short")
    return key


def sign(person: str, workspace: str, tier: str = "editor", now: int | None = None) -> str:
    stamp = int(time.time()) if now is None else now
    mac = hmac.new(_key(), f"{person}|{workspace}|{tier}|{stamp}".encode(), hashlib.sha256).hexdigest()
    return f"{person}|{workspace}|{tier}|{stamp}|{mac}"


def verify(value: str, now: int | None = None) -> tuple[str, str, str] | None:
    """`(person, workspace, tier)` a header names, or None when it is not the door's, or too old or too new."""
    try:
        person, workspace, tier, stamp, mac = value.split("|")
        good = hmac.new(_key(), f"{person}|{workspace}|{tier}|{stamp}".encode(), hashlib.sha256).hexdigest()
        current = int(time.time()) if now is None else now
        if (
            _SAFE.match(person)
            and _SAFE.match(workspace)
            and tier in TIERS
            and hmac.compare_digest(mac, good)
            and abs(current - int(stamp)) <= WINDOW_SECONDS
        ):
            return person, workspace, tier
    except (ValueError, OSError):
        pass
    return None


class LoamzSecurityManager(SupersetSecurityManager):
    """Trusts the door's header; refuses everything else."""

    def request_loader(self, request: Request) -> Any:
        value = request.headers.get(HEADER)
        who = verify(value) if value else None
        if who is None:
            # No header, no user: the login form is never a way in (AUTH_TYPE is the database one only so that Flask-AppBuilder starts).
            return None
        user = self._person(*who)
        # The person's short token for the Data server travels with the person for this request (SQL Lab runs a statement in a worker thread,
        # where the request is gone but the user is not): the connection mutator in superset_config reads it from there.
        if user is not None:
            user.loamz_token = request.headers.get("X-Loamz-Token")
        return user

    # ---- the person and their workspace's role

    def _person(self, person: str, workspace: str, tier: str) -> Any:
        if workspace == SERVICE_WORKSPACE:
            return self._service(person)
        username = f"{person}@{workspace}"[:64]
        user = self.find_user(username=username)
        if user is None:
            self._provision(username, person, workspace, tier)
            user = self.find_user(username=username)
        else:
            self._provision_database(workspace, tier, username)
        return user

    def _service(self, person: str) -> Any:
        """The Data server itself, to make a workspace's database: only it can sign for `loamz-data` in the workspace `_service`, and it is Superset's
        administrator. Nobody else gets this role: a person's workspace id is a Loamz id, never `_service`."""
        if person != SERVICE_PERSON:
            return None
        user = self.find_user(username=SERVICE_PERSON)
        if user is None:
            from sqlalchemy.exc import IntegrityError
            from sqlalchemy.orm import Session
            from werkzeug.security import generate_password_hash

            from superset import db

            with Session(db.engine) as session:
                try:
                    admin = session.query(self.role_model).filter_by(name="Admin").one()
                    session.add(
                        self.user_model(
                            username=SERVICE_PERSON, first_name="Loamz", last_name="Data", email="loamz-data@loamz.invalid", active=True,
                            roles=[admin], password=generate_password_hash(secrets.token_urlsafe(32)),
                        )
                    )
                    session.commit()
                except IntegrityError:
                    session.rollback()  # two requests made it at once: the other won
            user = self.find_user(username=SERVICE_PERSON)
        return user

    def _provision(self, username: str, person: str, workspace: str, tier: str) -> None:
        """Makes the person and their workspace's role in a session of its own: this runs while a request is being set up, in the middle of Superset's
        own transaction, and the framework's helpers (`add_user`, `add_role`) commit and fail there ("this transaction is closed")."""
        from sqlalchemy.exc import IntegrityError
        from sqlalchemy.orm import Session

        from superset import db
        from werkzeug.security import generate_password_hash

        with Session(db.engine) as session:
            try:
                role = self._role_in(session, workspace, tier)
                if session.query(self.user_model).filter_by(username=username).one_or_none() is None:
                    session.add(
                        self.user_model(
                            username=username,
                            first_name=person[:64],
                            last_name=workspace[:64],
                            email=f"{person}.{workspace}@loamz.invalid"[:64],
                            active=True,
                            roles=[role],
                            password=generate_password_hash(secrets.token_urlsafe(32)),
                        )
                    )
                session.commit()
            except IntegrityError:
                session.rollback()  # two requests made the same person at once: the other won

    def _provision_database(self, workspace: str, tier: str, username: str) -> None:
        """The role may use the workspace's database once the Data server has made it, which can be after the person first came. A person whose
        role in the workspace changed (a viewer made an analyst) is moved to the role of their tier now, so the change holds on their next request."""
        from sqlalchemy.orm import Session

        from superset import db

        with Session(db.engine) as session:
            role = self._role_in(session, workspace, tier)
            user = session.query(self.user_model).filter_by(username=username).one_or_none()
            if user is not None and [r.name for r in user.roles] != [role.name]:
                user.roles = [role]
            session.commit()

    def _role_in(self, session: Any, workspace: str, tier: str = "editor") -> Any:
        viewer = tier == "viewer"
        name = f"loamz:{workspace}:viewer" if viewer else f"loamz:{workspace}"
        role = session.query(self.role_model).filter_by(name=name).one_or_none()
        if role is None:
            role = self.role_model(name=name)
            base = session.query(self.role_model).filter(self.role_model.name.in_(["Gamma"] if viewer else ["Gamma", "sql_lab"])).all()
            role.permissions = list({pv.id: pv for r in base for pv in r.permissions}.values())
            if viewer:
                role.permissions = [
                    pv for pv in role.permissions if pv.permission.name == "can_read" or (pv.permission.name, pv.view_menu.name) in _VIEWER
                ]
            for permission, view in () if viewer else _EXTRA:
                pv = (
                    session.query(self.permissionview_model)
                    .join(self.permission_model)
                    .join(self.viewmenu_model)
                    .filter(self.permission_model.name == permission, self.viewmenu_model.name == view)
                    .one_or_none()
                )
                if pv is not None and pv not in role.permissions:
                    role.permissions.append(pv)
            session.add(role)
            session.flush()
        self._grant_database(session, role, workspace)
        return role

    def _grant_database(self, session: Any, role: Any, workspace: str) -> None:
        from superset.models.core import Database

        database = session.query(Database).filter_by(database_name=f"loamz-{workspace}").one_or_none()
        if database is None or not database.perm:
            return
        pv = (
            session.query(self.permissionview_model)
            .join(self.permission_model)
            .join(self.viewmenu_model)
            .filter(self.permission_model.name == "database_access", self.viewmenu_model.name == database.perm)
            .one_or_none()
        )
        if pv is not None and pv not in role.permissions:
            role.permissions.append(pv)
