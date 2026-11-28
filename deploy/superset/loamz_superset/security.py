"""Superset's sign-in and access, from what the Loamz door says (proposal 0019).

Superset runs behind the Data server's door, on a private address. For each request the door puts one header,
`X-Loamz-Identity: <person>|<workspace>|<tier>|<unix seconds>|<name>|<email>|<hmac-sha256 hex>` (name and email base64url), signed with a key only the door and this process know (the file named by
`LOAMZ_DOOR_KEY_FILE`). This manager accepts that header and nothing else: no password form, no cookie of Superset's own. A person is made on first
sight with Superset's own standard roles, never edited, so an upgrade keeps them right: a `viewer` has `Public` (read dashboards and charts,
nothing else); an `editor` (analysts, engineers, admins) has `Gamma` and `sql_lab`, plus `loamz-datasets` (make datasets, which Gamma cannot).
Which data an editor reaches is one more role, `loamz-data:<workspace>`, that grants only the workspace's own database (`loamz-<workspace>`).
A viewer has no database role: they see only the dashboards that name them as a viewer (Superset's dashboard viewers), which an editor chooses in
the dashboard's properties; queries still run on the Data server as the viewer, so their own grants decide what the charts hold. Everyone also has
`loamz-member:<workspace>` (no permissions), so people pickers list only the people of one workspace. Superset's rules then do the isolation: a dataset, chart or dashboard is listed only where the person can
reach its database, and SQL Lab runs only against databases they can reach. Databases, datasets and connection settings are made by the Data
server, never by people (Gamma cannot).
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import os
import re
import secrets
import time
from pathlib import Path
from typing import TYPE_CHECKING, Any

import logging

from loamz_superset.cache import scope
from superset.security import SupersetSecurityManager

logger = logging.getLogger(__name__)

if TYPE_CHECKING:
    from flask import Request

HEADER = "X-Loamz-Identity"
SERVICE_PERSON = "loamz-data"
SERVICE_WORKSPACE = "_service"
# The standard roles of each tier (made by `superset init`; `Public` needs PUBLIC_ROLE_LIKE = "Public").
STANDARD_ROLES = {"viewer": ("Public",), "editor": ("Gamma", "sql_lab", "loamz-datasets", "loamz-extensions")}
TIERS = tuple(STANDARD_ROLES)
# The one thing an editor needs beyond them: making datasets. They can only be made on a database the person reaches.
_DATASETS = (("can_write", "Dataset"), ("can_duplicate", "Dataset"), ("can_get_or_create_dataset", "Dataset"))
# And loading our extensions in SQL Lab (the compute picker): only Admin may by default.
_EXTENSIONS = tuple((p, "ExtensionsRestApi") for p in ("can_get_list", "can_get", "can_content", "can_info"))
_OWN_ROLES = {"loamz-datasets": _DATASETS, "loamz-extensions": _EXTENSIONS}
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


def _text(value: str) -> str:
    return base64.urlsafe_b64encode(value.encode()).decode().rstrip("=")


def _plain(value: str) -> str:
    return base64.urlsafe_b64decode(value + "=" * (-len(value) % 4)).decode()


def sign(person: str, workspace: str, tier: str = "editor", name: str = "", email: str = "", now: int | None = None) -> str:
    stamp = int(time.time()) if now is None else now
    said = f"{person}|{workspace}|{tier}|{stamp}|{_text(name)}|{_text(email)}"
    return f"{said}|{hmac.new(_key(), said.encode(), hashlib.sha256).hexdigest()}"


def verify(value: str, now: int | None = None) -> tuple[str, str, str, str, str] | None:
    """`(person, workspace, tier, name, email)` a header names, or None when it is not the door's, or too old or too new."""
    try:
        person, workspace, tier, stamp, name, email, mac = value.split("|")
        said = f"{person}|{workspace}|{tier}|{stamp}|{name}|{email}"
        good = hmac.new(_key(), said.encode(), hashlib.sha256).hexdigest()
        current = int(time.time()) if now is None else now
        if (
            _SAFE.match(person)
            and _SAFE.match(workspace)
            and tier in TIERS
            and hmac.compare_digest(mac, good)
            and abs(current - int(stamp)) <= WINDOW_SECONDS
        ):
            return person, workspace, tier, _plain(name)[:128], _plain(email)[:128]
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
            g.loamz_cache_scope = scope(who)
            user.loamz_token = request.headers.get("X-Loamz-Token")
        return user

    # ---- the person and their workspace's role

    def _person(self, person: str, workspace: str, tier: str, name: str, email: str) -> Any:
        if workspace == SERVICE_WORKSPACE:
            return self._service(person)
        username = f"{person}@{workspace}"
        if len(username) > 64:
            username = hashlib.sha256(username.encode()).hexdigest()
        user = self.find_user(username=username)
        self._provision(username, workspace, tier, name or person, email)
        return self.find_user(username=username)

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

    def _provision(self, username: str, workspace: str, tier: str, name: str, email: str) -> None:
        """Keeps the person as the door says they are now: their name, the roles of their tier (a viewer made an analyst changes on the next
        request), and the entry people pickers show. In a session of its own: this runs while a request is being set up, in the middle of Superset's
        own transaction, and the framework's helpers (`add_user`, `add_role`) commit and fail there ("this transaction is closed")."""
        from sqlalchemy.exc import IntegrityError
        from sqlalchemy.orm import Session

        from superset import db
        from superset.subjects.models import Subject
        from superset.subjects.types import SubjectType
        from werkzeug.security import generate_password_hash

        with Session(db.engine) as session:
            try:
                roles = self._roles_of(session, workspace, tier)
                user = session.query(self.user_model).filter_by(username=username).one_or_none()
                if user is None:
                    user = self.user_model(
                        username=username,
                        first_name=name[:64],
                        last_name="",
                        # Superset wants an address of its own per user; the person's real one is what the picker shows (below).
                        email=f"{hashlib.sha256(username.encode()).hexdigest()[:32]}@loamz.invalid",
                        active=True,
                        roles=roles,
                        password=generate_password_hash(secrets.token_urlsafe(32)),
                    )
                    session.add(user)
                    session.flush()
                else:
                    if (user.first_name, user.last_name) != (name[:64], ""):
                        user.first_name, user.last_name = name[:64], ""
                    if {r.name for r in user.roles} != {r.name for r in roles}:
                        user.roles = roles
                subject = session.query(Subject).filter_by(user_id=user.id).one_or_none()
                if subject is None:
                    session.add(Subject(label=name, secondary_label=email or None, extra_search=email or None, active=True, type=SubjectType.USER, user_id=user.id))
                elif (subject.label, subject.secondary_label) != (name, email or None):
                    subject.label, subject.secondary_label, subject.extra_search = name, email or None, email or None
                session.commit()
            except IntegrityError:
                session.rollback()  # two requests made the same person at once: the other won

    def _roles_of(self, session: Any, workspace: str, tier: str) -> list[Any]:
        names = STANDARD_ROLES[tier]
        found = {r.name: r for r in session.query(self.role_model).filter(self.role_model.name.in_(names)).all()}
        for own, permissions in _OWN_ROLES.items():
            if own in names and own not in found:
                found[own] = self._role(session, own, permissions)
        missing = [n for n in names if n not in found]
        if missing:
            raise RuntimeError(f"Superset's roles {missing} are missing: run `superset init`")
        roles = [*(found[n] for n in names), self._role(session, f"loamz-member:{workspace}", ())]
        if tier != "viewer":
            data = self._role(session, f"loamz-data:{workspace}", ())
            self._grant_database(session, data, workspace)
            roles.append(data)
        return roles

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
