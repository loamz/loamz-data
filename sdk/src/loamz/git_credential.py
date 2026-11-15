"""``git-credential-loamz``: git's credential helper for the Workspace editor.

Git runs it as ``git-credential-loamz get`` with what it knows on standard input (``protocol=https``, ``host=github.com``) and expects
``username=`` and ``password=`` lines back. The answer comes from the token the person saved in the console for that host, asked for with
the editor's own token. With nothing saved it says nothing, and git asks as it always does. ``store`` and ``erase`` do nothing: a token
is saved, changed and removed in the console, never here.
"""

from __future__ import annotations

import os
import sys
from typing import TextIO

from ._json import obj, text
from .client import Client
from .errors import LoamzError


def read_request(stream: TextIO) -> dict[str, str]:
    """The ``key=value`` lines git sends, up to a blank line."""
    fields: dict[str, str] = {}
    for line in stream:
        line = line.rstrip("\n")
        if not line:
            break
        key, _, value = line.partition("=")
        fields[key] = value
    return fields


def credential_for(client: Client, workspace: str, host: str) -> tuple[str, str] | None:
    """The saved user name and token for a host, or None when there are none (or they cannot be had)."""
    try:
        answer = obj(client._send("GET", f"/api/v1/workspaces/{workspace}/git-credentials/{host}/secret"))
    except LoamzError:
        return None
    return text(answer, "username"), text(answer, "token")


def main(argv: list[str] | None = None, stdin: TextIO | None = None, stdout: TextIO | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    if not args or args[0] != "get":
        return 0
    request = read_request(stdin or sys.stdin)
    workspace = os.environ.get("LOAMZ_WORKSPACE", "")
    host = request.get("host", "").lower()
    if request.get("protocol") != "https" or not host or not workspace:
        return 0
    with Client() as client:
        found = credential_for(client, workspace, host)
    if found and found[0] and found[1]:
        out = stdout or sys.stdout
        out.write(f"username={found[0]}\npassword={found[1]}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
