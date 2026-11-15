"""MLflow's `authorization_function` for Loamz: who is calling is whoever the Data server says, and nobody else.

MLflow runs behind the Data server's door, on a private address. The door signs the person it has already authenticated into one header,
`X-Loamz-Identity: <person>|<unix seconds>|<hmac-sha256 hex>`, with a key only it and this process know (file named by `LOAMZ_DOOR_KEY_FILE`).
This function accepts that header and nothing else: no password, no cookie, no token of MLflow's own. A person MLflow has not met is created
on first sight, with no permissions: what they may do comes from the roles and grants the Data server writes (`ai/mlflow/native.rs`).

Used with `authorization_function = loamz_auth:authenticate` in `auth.ini`, and `--app-name basic-auth --enable-workspaces`.
"""

import hashlib
import hmac
import os
import secrets
import time
from pathlib import Path

from flask import Response, request
from werkzeug.datastructures import Authorization

HEADER = "X-Loamz-Identity"
# Longer than clocks drift on one computer or between two in one rack, shorter than a stolen header is worth.
WINDOW_SECONDS = 120


def _key() -> bytes:
    path = os.environ.get("LOAMZ_DOOR_KEY_FILE")
    if not path:
        raise RuntimeError("LOAMZ_DOOR_KEY_FILE must name the file holding the door's key")
    key = Path(path).read_text(encoding="utf-8").strip().encode()
    if len(key) < 16:
        raise RuntimeError("the door's key is too short")
    return key


def sign(person: str, now: int | None = None) -> str:
    stamp = int(time.time()) if now is None else now
    mac = hmac.new(_key(), f"{person}|{stamp}".encode(), hashlib.sha256).hexdigest()
    return f"{person}|{stamp}|{mac}"


def verify(value: str, now: int | None = None) -> str | None:
    """The person a header names, or None when it is not the door's, or is too old or too new."""
    try:
        person, stamp, mac = value.rsplit("|", 2)
        good = hmac.new(_key(), f"{person}|{stamp}".encode(), hashlib.sha256).hexdigest()
        current = int(time.time()) if now is None else now
        if person and hmac.compare_digest(mac, good) and abs(current - int(stamp)) <= WINDOW_SECONDS:
            return person
    except (ValueError, OSError):
        pass
    return None


def authenticate() -> Authorization | Response:
    from mlflow.server.auth import store

    value = request.headers.get(HEADER)
    person = verify(value) if value else None
    if person is None:
        return Response("sign in through Loamz", 401)
    if not store.has_user(person):
        # A password nobody knows: this account can only be reached through the door.
        store.create_user(person, secrets.token_urlsafe(32), is_admin=False)
    return Authorization("basic", {"username": person, "password": ""})
