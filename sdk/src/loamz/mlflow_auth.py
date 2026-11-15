"""Signs MLflow's requests with the editor's own token, so `mlflow.start_run()` needs no setup inside the Workspace editor.

MLflow finds this by name (`MLFLOW_TRACKING_AUTH=loamz`, an entry point of the `mlflow.request_auth_provider` group). The token is read again for
every request, as the editor's token is renewed in place; it is never kept, logged or put in an error. MLflow must be installed for this to load.
"""

from __future__ import annotations

import os
from pathlib import Path

import requests
from mlflow.tracking.request_auth.abstract_request_auth_provider import (
    RequestAuthProvider,
)


class _Bearer(requests.auth.AuthBase):
    def __init__(self, path: Path) -> None:
        self._path = path

    def __call__(self, r: requests.PreparedRequest) -> requests.PreparedRequest:
        token = self._path.read_text().strip() if self._path.is_file() else os.environ.get("LOAMZ_TOKEN", "")
        if token:
            r.headers["Authorization"] = f"Bearer {token}"
        return r


class LoamzAuthProvider(RequestAuthProvider):
    def get_name(self) -> str:
        return "loamz"

    def get_auth(self) -> requests.auth.AuthBase:
        return _Bearer(Path(os.environ.get("LOAMZ_TOKEN_FILE", "/run/loamz/token")))
