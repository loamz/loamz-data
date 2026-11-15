"""The default connection of a program that runs inside the Workspace editor or a notebook.

The editor sets ``LOAMZ_URL``, ``LOAMZ_TOKEN_FILE`` (renewed while the editor runs), ``LOAMZ_WORKSPACE`` and, once a compute is
attached, ``LOAMZ_COMPUTE``. ``loamz.workspace`` and ``loamz.sql(...)`` use them, so a notebook needs no set-up code::

    import loamz
    loamz.sql("SELECT * FROM nyc.main.trips LIMIT 10").to_pandas()
    loamz.workspace.whoami()
"""

from __future__ import annotations

from collections.abc import Sequence
from pathlib import Path

from loamz.client import Client, RunHandle, WorkspaceHandle
from loamz.models import Compute, Me, Run, Schedule, TableDescription
from loamz.sql import Rows


class Session:
    """The client and workspace named by the environment, made when first used (nothing is called on import)."""

    def __init__(self) -> None:
        self._client: Client | None = None
        self._handle: WorkspaceHandle | None = None

    @property
    def client(self) -> Client:
        if self._client is None:
            self._client = Client()
        return self._client

    @property
    def handle(self) -> WorkspaceHandle:
        """The workspace this program works in (``LOAMZ_WORKSPACE``, else the person's first workspace)."""
        if self._handle is None:
            self._handle = self.client.workspace()
        return self._handle

    def reset(self) -> None:
        """Forget the connection and the choice of compute; the next call reads the environment again."""
        if self._client is not None:
            self._client.close()
        self._client = None
        self._handle = None

    @property
    def id(self) -> str:
        return self.handle.id

    @property
    def name(self) -> str:
        return self.handle.name

    @property
    def compute(self) -> str | None:
        """The compute used when none is named (``None``: the server chooses)."""
        return self.handle.compute

    def use_compute(self, name_or_id: str | None) -> None:
        """Attach a compute: later SQL and runs use it."""
        self.handle.use_compute(name_or_id)

    def whoami(self) -> Me:
        return self.client.me()

    def computes(self) -> list[Compute]:
        return self.handle.computes()

    def sql(self, statement: str, *, limit: int = 1000, wait_s: int = 30, compute: str | None = None) -> Rows:
        return self.handle.sql(statement, limit=limit, wait_s=wait_s, compute=compute)

    def run(
        self,
        file: str | Path | tuple[str, str] | None = None,
        *,
        script: str | None = None,
        compute: str | None = None,
        python_path: Sequence[str | tuple[str, str]] = (),
        inputs: Sequence[str] = (),
        reads: Sequence[str] = (),
        output: str | None = None,
        table_writes: Sequence[str] = (),
        title: str | None = None,
    ) -> RunHandle:
        return self.handle.run(
            file,
            script=script,
            compute=compute,
            python_path=python_path,
            inputs=inputs,
            reads=reads,
            output=output,
            table_writes=table_writes,
            title=title,
        )

    def runs(self, *, kind: str | None = None, state: str | None = None, limit: int = 50) -> list[Run]:
        return self.handle.runs(kind=kind, state=state, limit=limit)

    def schedules(self) -> list[Schedule]:
        return self.handle.schedules()

    def describe(self, full_name: str) -> TableDescription:
        return self.handle.describe(full_name)
