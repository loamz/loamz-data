"""Superset's sign-in and access, from what the Loamz door says (proposal 0019).

Superset runs behind the Data server's door, on a private address. For each request the door puts one header,
`X-Loamz-Identity: <person>|<workspace>|<tier>|<unix seconds>|<hmac-sha256 hex>`, signed with a key only the door and this process know (the file named by
`LOAMZ_DOOR_KEY_FILE`). This manager accepts that header and nothing else: no password form, no cookie of Superset's own. A person is made on first
sight with Superset's own standard roles, never edited, so an upgrade keeps them right: a `viewer` has `Public` (read dashboards and charts,
nothing else); an `editor` (analysts, engineers, admins) has `Gamma` and `sql_lab`, plus `loamz-datasets` (make datasets, which Gamma cannot).
Which data they reach is one more role, `loamz-data:<workspace>`, that grants only the workspace's own database (`loamz-<workspace>`). Superset's rules then do the isolation: a dataset, chart or dashboard is listed only where the person can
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
# The standard roles of each tier (made by `superset init`; `Public` needs PUBLIC_ROLE_LIKE = "Public").
STANDARD_ROLES = {"viewer": ("Public",), "editor": ("Gamma", "sql_lab", "loamz-datasets")}
TIERS = tuple(STANDARD_ROLES)
# The one thing an editor needs beyond them: making datasets. They can only be made on a database the person reaches.
_DATASETS = (("can_write", "Dataset"), ("can_duplicate", "Dataset"), ("can_get_or_create_dataset", "Dataset"))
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
        from flask import g

        # Making a person writes rows that ask "who is signed in" for their audit columns, which asks this loader again, inside itself: the
        # second ask is answered "nobody", or the two wait on each other for a database connection.
        if getattr(g, "_loamz_signing_in", False):
            return None
        g._loamz_signing_in = True
        try:
            user = self._person(*who)
        finally:
            g._loamz_signing_in = False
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
            self._provision_roles(workspace, tier, username)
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
        """Makes the person in a session of its own: this runs while a request is being set up, in the middle of Superset's own transaction, and the
        framework's helpers (`add_user`, `add_role`) commit and fail there ("this transaction is closed")."""
        from sqlalchemy.exc import IntegrityError
        from sqlalchemy.orm import Session

        from superset import db
        from werkzeug.security import generate_password_hash

        with Session(db.engine) as session:
            try:
                roles = self._roles_of(session, workspace, tier)
                if session.query(self.user_model).filter_by(username=username).one_or_none() is None:
                    session.add(
                        self.user_model(
                            username=username,
                            first_name=person[:64],
                            last_name=workspace[:64],
                            email=f"{person}.{workspace}@loamz.invalid"[:64],
                            active=True,
                            roles=roles,
                            password=generate_password_hash(secrets.token_urlsafe(32)),
                        )
                    )
                session.commit()
            except IntegrityError:
                session.rollback()  # two requests made the same person at once: the other won

    def _provision_roles(self, workspace: str, tier: str, username: str) -> None:
        """Keeps the person's roles as their tier says now (a viewer made an analyst changes on the next request), and the workspace's role able
        to reach its database, which the Data server may have made after the person first came."""
        from sqlalchemy.orm import Session

        from superset import db

        with Session(db.engine) as session:
            roles = self._roles_of(session, workspace, tier)
            user = session.query(self.user_model).filter_by(username=username).one_or_none()
            if user is not None and {r.name for r in user.roles} != {r.name for r in roles}:
                user.roles = roles
            session.commit()

    def _roles_of(self, session: Any, workspace: str, tier: str) -> list[Any]:
        names = STANDARD_ROLES[tier]
        found = {r.name: r for r in session.query(self.role_model).filter(self.role_model.name.in_(names)).all()}
        if "loamz-datasets" in names and "loamz-datasets" not in found:
            found["loamz-datasets"] = self._role(session, "loamz-datasets", _DATASETS)
        missing = [n for n in names if n not in found]
        if missing:
            raise RuntimeError(f"Superset's roles {missing} are missing: run `superset init`")
        data = self._role(session, f"loamz-data:{workspace}", ())
        self._grant_database(session, data, workspace)
        return [*(found[n] for n in names), data]

    def _role(self, session: Any, name: str, permissions: tuple[tuple[str, str], ...]) -> Any:
        role = session.query(self.role_model).filter_by(name=name).one_or_none()
        if role is None:
            role = self.role_model(name=name)
            for permission, view in permissions:
                pv = (
                    session.query(self.permissionview_model)
                    .join(self.permission_model)
                    .join(self.viewmenu_model)
                    .filter(self.permission_model.name == permission, self.viewmenu_model.name == view)
                    .one_or_none()
                )
                if pv is not None:
                    role.permissions.append(pv)
            session.add(role)
            session.flush()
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
