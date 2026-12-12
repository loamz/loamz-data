"""Loamz Data Python SDK and CLI.

In a notebook or a script inside the Workspace editor (which sets the environment), no set-up is needed::

    import loamz
    loamz.sql("SELECT * FROM nyc.main.trips LIMIT 10").to_pandas()
    loamz.workspace.use_compute("this-machine")
    loamz.run("etl/daily.py", output="nyc.main.results").result()

and in a notebook ``%load_ext loamz`` gives ``%sql`` and ``%%sql``.
"""

from __future__ import annotations

import os
from collections.abc import Sequence
from pathlib import Path
from typing import TYPE_CHECKING

from loamz import polars
from loamz.client import Client, RunHandle, WorkspaceHandle
from loamz.errors import LoamzError
from loamz.models import (
    Column,
    Compute,
    Me,
    Run,
    Securable,
    TableDescription,
    Workspace,
)
from loamz.polars import TableHandle
from loamz.session import Session
from loamz.sql import Rows

if TYPE_CHECKING:
    from IPython.core.interactiveshell import InteractiveShell

#: The connection named by the environment (``LOAMZ_URL``, ``LOAMZ_TOKEN_FILE``, ``LOAMZ_WORKSPACE``, ``LOAMZ_COMPUTE``).
workspace = Session()


def sql(statement: str, *, limit: int = 1000, wait_s: int = 30, compute: str | None = None) -> Rows:
    """Run a SQL statement on a compute (default: the attached one) and return its rows."""
    return workspace.sql(statement, limit=limit, wait_s=wait_s, compute=compute)


def computes() -> list[Compute]:
    """The compute attached to the workspace."""
    return workspace.computes()


def run(
    file: str | Path | tuple[str, str] | None = None,
    *,
    script: str | None = None,
    compute: str | None = None,
    python_path: Sequence[str | tuple[str, str]] = (),
    inputs: Sequence[str] = (),
    reads: Sequence[str] = (),
    output: str | None = None,
    table_writes: Sequence[str] = (),
    secrets: Sequence[str] = (),
    title: str | None = None,
) -> RunHandle:
    """Run a Python file or script as a job on a compute; ``.result()`` on the handle waits for it."""
    return workspace.run(
        file,
        script=script,
        compute=compute,
        python_path=python_path,
        inputs=inputs,
        reads=reads,
        output=output,
        table_writes=table_writes,
        secrets=secrets,
        title=title,
    )


def secret(name: str) -> str:
    """Inside a job: the value of a secret the job asked for (``secrets=["name"]``). It is only given to the job, and scrubbed from its output."""
    value = os.environ.get(f"LOAMZ_SECRET_{name.upper()}")
    if value is None:
        raise KeyError(f"this run was not given a secret named {name!r}: ask for it with secrets=[{name!r}] when you run the job")
    return value


def runs(*, kind: str | None = None, state: str | None = None, limit: int = 50) -> list[Run]:
    """The workspace's recent runs."""
    return workspace.runs(kind=kind, state=state, limit=limit)


def load_ipython_extension(ipython: InteractiveShell) -> None:
    """``%load_ext loamz``: adds ``%sql``, ``%%sql`` and ``%loamz_compute``."""
    from loamz.notebook import load_ipython_extension as load

    load(ipython)


__all__ = [
    "Client",
    "Column",
    "Compute",
    "LoamzError",
    "Me",
    "Rows",
    "Run",
    "RunHandle",
    "Securable",
    "Session",
    "TableDescription",
    "TableHandle",
    "Workspace",
    "WorkspaceHandle",
    "computes",
    "load_ipython_extension",
    "polars",
    "run",
    "runs",
    "secret",
    "sql",
    "workspace",
]
