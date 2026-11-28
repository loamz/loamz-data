"""Cache temporary Superset UI state under the signed Loamz identity."""

import hashlib
import os
from pathlib import Path
from urllib.parse import quote

from flask import g, has_request_context, request


def redis_url(db: int) -> str:
    # A file reference is required. No password in settings, process arguments, or a container environment.
    password = Path(os.environ["LOAMZ_SUPERSET_REDIS_PASSWORD_FILE"]).read_text().strip()
    port = int(os.environ.get("LOAMZ_SUPERSET_REDIS_PORT", "6379"))
    if not password or not 1 <= port <= 65535:
        raise RuntimeError("Superset Redis needs a password file and a valid loopback port")
    return f"redis://:{quote(password, safe='')}@127.0.0.1:{port}/{db}"


def scope(who: tuple[str, str, str, str, str]) -> str:
    return hashlib.sha256("\0".join(who[:3]).encode()).hexdigest()


def rate_identity() -> str:
    from loamz_superset.security import HEADER, verify

    who = verify(request.headers.get(HEADER, ""))
    return scope(who) if who else "unsigned"


def ui_cache(kind: str) -> dict:
    def prefix() -> str:
        identity = getattr(g, "loamz_cache_scope", None) if has_request_context() else None
        if identity is None:
            raise RuntimeError("Superset UI cache requires a signed Loamz request")
        return f"loamz:ui:v1:{kind}:{identity}:"

    return {
        "CACHE_TYPE": "RedisCache",
        "CACHE_REDIS_URL": redis_url(0),
        "CACHE_OPTIONS": {"socket_connect_timeout": 2, "socket_timeout": 2},
        "CACHE_KEY_PREFIX": prefix,
        "CACHE_DEFAULT_TIMEOUT": 3600,
        "REFRESH_TIMEOUT_ON_RETRIEVAL": False,
    }
