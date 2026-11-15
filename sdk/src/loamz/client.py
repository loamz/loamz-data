from __future__ import annotations

import os
import re
import time
from collections.abc import Iterator, Sequence
from pathlib import Path

import httpx

from loamz._json import JsonObject, JsonValue, integer, items, obj, text
from loamz.duck import TableHandle
from loamz.errors import LoamzError
from loamz.models import (
    Column,
    Compute,
    Me,
    Run,
    Schedule,
    Securable,
    TableDescription,
    Workspace,
)
from loamz.sql import Rows

DEFAULT_URL = "http://127.0.0.1:8020"
_UUID = re.compile(r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$")


class _TokenAuth(httpx.Auth):
    """Adds the bearer token to every request, read again each time: a token file that is renewed (an editor's) keeps working."""

    def __init__(self, client: Client) -> None:
        self._client = client

    def auth_flow(self, request: httpx.Request) -> Iterator[httpx.Request]:
        token = self._client.token
        if token:
            request.headers["Authorization"] = f"Bearer {token}"
        yield request


class Client:
    """Client for the Loamz Data API.

    Settings come from the arguments, else from the environment: ``LOAMZ_URL``; the token from ``LOAMZ_TOKEN`` or the file
    ``LOAMZ_TOKEN_FILE`` (read again on every request); the workspace from ``LOAMZ_WORKSPACE`` and the compute from
    ``LOAMZ_COMPUTE`` (see :meth:`workspace`).
    """

    def __init__(
        self,
        base_url: str | None = None,
        *,
        token: str | None = None,
        token_file: str | Path | None = None,
        transport: httpx.BaseTransport | None = None,
    ) -> None:
        self.base_url = (base_url or os.environ.get("LOAMZ_URL") or DEFAULT_URL).rstrip("/")
        self._token = token
        self._token_file = token_file
        self._http = httpx.Client(
            base_url=self.base_url,
            headers={"Accept": "application/json", "User-Agent": "loamz-python/0.1.0"},
            auth=_TokenAuth(self),
            timeout=120.0,
            transport=transport,
        )

    @property
    def token(self) -> str:
        """The token to send now: the argument, else ``LOAMZ_TOKEN``, else the contents of the token file (read fresh)."""
        found = self._token or os.environ.get("LOAMZ_TOKEN")
        if found:
            return found
        path = self._token_file or os.environ.get("LOAMZ_TOKEN_FILE")
        if path:
            file = Path(path).expanduser()
            if file.is_file():
                return file.read_text(encoding="utf-8").strip()
        return ""

    def close(self) -> None:
        self._http.close()

    def __enter__(self) -> Client:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()

    def _send(
        self,
        method: str,
        path: str,
        *,
        json: JsonObject | None = None,
        params: dict[str, str] | None = None,
    ) -> JsonValue:
        response = self._http.request(method, path, json=json, params=params)
        if response.status_code >= 400:
            raise LoamzError.from_response(response)
        if response.status_code == 204 or not response.content:
            return None
        value: JsonValue = response.json()
        return value

    def me(self) -> Me:
        """Fetch current user identity and accessible workspaces."""
        return Me.from_dict(obj(self._send("GET", "/api/v1/me")))

    def workspaces(self) -> list[Workspace]:
        """List all workspaces accessible to the user."""
        return self.me().workspaces

    def workspace(self, name_or_id: str | None = None) -> WorkspaceHandle:
        """A handle to a workspace by its id or name.

        With no argument: ``LOAMZ_WORKSPACE``, else the first workspace that is not the person's own space, else the first.
        """
        wanted = name_or_id or os.environ.get("LOAMZ_WORKSPACE") or None
        all_ws = self.workspaces()
        if wanted is None:
            if not all_ws:
                raise LoamzError(status=404, title="Not Found", detail="No workspaces are available to this person")
            chosen = next((w for w in all_ws if w.org_alias != "Personal"), all_ws[0])
            return WorkspaceHandle(chosen.id, client=self, name=chosen.name)
        for w in all_ws:
            if w.id == wanted:
                return WorkspaceHandle(w.id, client=self, name=w.name)
        for w in all_ws:
            if w.name == wanted:
                return WorkspaceHandle(w.id, client=self, name=w.name)
        raise LoamzError(
            status=404,
            title="Not Found",
            detail=f"Workspace '{wanted}' was not found in accessible workspaces",
        )


class RunHandle:
    """A run that was started: wait for it, read its output, cancel it."""

    def __init__(self, workspace: WorkspaceHandle, run: Run) -> None:
        self.workspace = workspace
        self.run = run

    def __repr__(self) -> str:
        return f"RunHandle(id={self.run.id!r}, state={self.run.state!r})"

    @property
    def id(self) -> str:
        return self.run.id

    @property
    def state(self) -> str:
        return self.run.state

    def refresh(self) -> Run:
        """Ask the server how the run is now."""
        self.run = self.workspace.get_run(self.run.id)
        return self.run

    def wait(self, timeout: float = 900.0, poll: float = 0.5) -> Run:
        """Wait until the run has ended, whatever way it ended, and return it."""
        self.run = self.workspace._wait(self.run, timeout=timeout, poll=poll)
        return self.run

    def result(self, timeout: float = 900.0, poll: float = 0.5) -> Run:
        """Wait until the run has ended and return it; raise if it did not succeed."""
        run = self.wait(timeout=timeout, poll=poll)
        if run.state != "succeeded":
            lines = run.stderr.strip().splitlines()
            detail = run.error or (lines[-1] if lines else "")
            raise LoamzError(status=400, title=f"Run {run.state}", detail=detail or f"the run ended {run.state}")
        return run

    def logs(self) -> tuple[str, str]:
        """What the run printed: ``(stdout, stderr)``."""
        run = self.refresh()
        return run.stdout, run.stderr

    def cancel(self) -> Run:
        """Stop the run (at once if it has not started, else when its compute next checks in)."""
        self.run = self.workspace.cancel(self.run.id)
        return self.run

    def rows(self) -> Rows:
        """The rows of a SQL run."""
        return Rows(columns=self.run.columns, rows=[list(r) for r in self.run.rows])


class WorkspaceHandle:
    """Scoped workspace operations: catalogs, tables, compute, SQL, runs and schedules."""

    def __init__(
        self,
        workspace_id: str,
        *,
        client: Client,
        name: str = "",
        compute: str | None = None,
    ) -> None:
        self.id = workspace_id
        self.client = client
        self.name = name
        self._compute = compute

    def __repr__(self) -> str:
        return f"WorkspaceHandle(id={self.id!r}, name={self.name!r})"

    def _path(self, tail: str) -> str:
        return f"/api/v1/workspaces/{self.id}{tail}"

    # ---- catalog ----------------------------------------------------------------------------------------------------------

    def _children(self, parent: str) -> list[JsonObject]:
        return items(self.client._send("GET", self._path(f"/securables?parent_id={parent}")))

    def catalogs(self) -> list[Securable]:
        """List top-level catalogs in this workspace."""
        return [Securable.from_dict(i) for i in self._children("")]

    def schemas(self, catalog: str) -> list[Securable]:
        """List the schemas of a catalog (by name or id)."""
        cat = next((c for c in self.catalogs() if catalog in (c.id, c.name)), None)
        if cat is None:
            raise LoamzError(status=404, title="Not Found", detail=f"Catalog '{catalog}' not found in workspace '{self.id}'")
        return [Securable.from_dict(i) for i in self._children(cat.id)]

    def tables(self, catalog: str, schema: str) -> list[Securable]:
        """List tables within a specific catalog and schema."""
        sch = next((s for s in self.schemas(catalog) if schema in (s.id, s.name)), None)
        if sch is None:
            raise LoamzError(status=404, title="Not Found", detail=f"Schema '{schema}' not found in catalog '{catalog}'")
        return [Securable.from_dict(i) for i in self._children(sch.id) if i.get("kind") == "table"]

    def securable_id(self, name_or_id: str) -> str:
        """The id of a catalog object from its id or its full name (``catalog.schema.name``, ``catalog.schema`` or ``catalog``)."""
        if _UUID.match(name_or_id):
            return name_or_id
        parent = ""
        parts = name_or_id.split(".")
        for name in parts:
            found = next((i for i in self._children(parent) if i.get("name") == name), None)
            if found is None:
                if len(parts) == 1:
                    return name_or_id  # not a catalog name: an id of some other shape, used as it is
                raise LoamzError(status=404, title="Not Found", detail=f"{name_or_id} was not found")
            parent = text(found, "id")
        return parent

    def volume_id(self, name_or_id: str) -> str:
        """The id of a volume, from its id or its full name `catalog.schema.volume`."""
        return self.securable_id(name_or_id)

    def table(self, full_name: str) -> TableHandle:
        """Create a handle to an Iceberg table (e.g. 'catalog.schema.table')."""
        return TableHandle(
            full_name,
            workspace_id=self.id,
            base_url=self.client.base_url,
            token=self.client.token,
            describe=self.describe,
        )

    def describe(self, full_name: str) -> TableDescription:
        """What a table is: columns with what its files recorded about each, owner, size, where it is stored.

        Reads only the table's own metadata: no compute is used and no data is read.
        """
        table_id = self.securable_id(full_name)
        entry = obj(self.client._send("GET", self._path(f"/securables/{table_id}")))
        info = obj(self.client._send("GET", self._path(f"/tables/{table_id}")))
        per_column: dict[str, JsonObject] = {}
        try:
            stats = obj(self.client._send("GET", self._path(f"/tables/{table_id}/stats")))
            per_column = {text(c, "name"): c for c in items(stats, "columns")}
        except LoamzError as e:
            if e.status not in (403, 404):
                raise
        summary = obj(info.get("stats"))
        columns: list[Column] = []
        for c in items(info, "columns"):
            name = text(c, "name")
            kind = c.get("type")
            seen = per_column.get(name, {})
            columns.append(
                Column(
                    id=integer(c, "id"),
                    name=name,
                    type=kind if isinstance(kind, str) else str(kind),
                    required=c.get("required") is True,
                    values=integer(seen, "values") if "values" in seen else None,
                    nulls=integer(seen, "nulls") if "nulls" in seen else None,
                    min=text(seen, "min") if seen.get("min") is not None else None,
                    max=text(seen, "max") if seen.get("max") is not None else None,
                )
            )
        snapshots = info.get("snapshots")
        return TableDescription(
            name=full_name,
            id=table_id,
            owner=text(entry, "owner"),
            columns=columns,
            records=_maybe_int(summary.get("records")),
            data_files=_maybe_int(summary.get("data_files")),
            size_bytes=_maybe_int(summary.get("size_bytes")),
            location=text(info, "location"),
            snapshots=len(snapshots) if isinstance(snapshots, list) else 0,
            classification=text(entry, "classification", "normal"),
        )

    # ---- compute ----------------------------------------------------------------------------------------------------------

    def computes(self) -> list[Compute]:
        """The compute attached to this workspace (machines and serverless warehouses)."""
        return [Compute.from_dict(i) for i in items(self.client._send("GET", self._path("/compute/targets")))]

    @property
    def compute(self) -> str | None:
        """The compute used when none is named: the one chosen with :meth:`use_compute`, else ``LOAMZ_COMPUTE``."""
        return self._compute or os.environ.get("LOAMZ_COMPUTE") or None

    def use_compute(self, name_or_id: str | None) -> None:
        """Make this compute the default for SQL and runs on this handle (``None`` goes back to ``LOAMZ_COMPUTE``)."""
        self._compute = name_or_id

    def compute_id(self, name_or_id: str | None = None) -> str | None:
        """The id of a compute from its name or id; with no argument the default one, or ``None`` to let the server choose."""
        wanted = name_or_id or self.compute
        if not wanted:
            return None
        if _UUID.match(wanted):
            return wanted
        found = next((c for c in self.computes() if c.name == wanted or c.id == wanted), None)
        if found is None:
            raise LoamzError(status=404, title="Not Found", detail=f"Compute '{wanted}' was not found in workspace '{self.name or self.id}'")
        return found.id

    def start_compute(self, name_or_id: str | None = None) -> None:
        """Start serverless compute now (it also starts when a statement arrives). Workspace admins."""
        target = self.compute_id(name_or_id)
        if target is None:
            raise LoamzError(status=400, title="Bad Request", detail="Name the compute to start")
        self.client._send("POST", self._path(f"/compute/targets/{target}/start"), json={})

    def stop_compute(self, name_or_id: str | None = None) -> None:
        """Stop serverless compute now. Workspace admins."""
        target = self.compute_id(name_or_id)
        if target is None:
            raise LoamzError(status=400, title="Bad Request", detail="Name the compute to stop")
        self.client._send("POST", self._path(f"/compute/targets/{target}/stop"), json={})

    # ---- SQL --------------------------------------------------------------------------------------------------------------

    def sql(
        self,
        statement: str,
        *,
        limit: int = 1000,
        wait_s: int = 30,
        compute: str | None = None,
    ) -> Rows:
        """Run a SQL statement on a compute and wait for its rows.

        ``compute`` is a compute's name or id; without it the default is used (:meth:`use_compute`, ``LOAMZ_COMPUTE``), and
        without that the server picks one.
        """
        body: JsonObject = {"sql": statement, "limit": limit, "wait_s": min(wait_s, 60)}
        target = self.compute_id(compute)
        if target:
            body["target"] = target
        run = Run.from_dict(obj(self.client._send("POST", self._path("/sql/statements"), json=body)))
        run = self._wait(run, timeout=600.0, poll=0.5)
        if run.state != "succeeded":
            raise LoamzError(status=400, title="Query Failed", detail=run.error or f"Run ended in state '{run.state}'")
        return Rows(columns=run.columns, rows=run.rows)

    # ---- runs -------------------------------------------------------------------------------------------------------------

    def get_run(self, run_id: str) -> Run:
        return Run.from_dict(obj(self.client._send("GET", self._path(f"/runs/{run_id}"))))

    def _wait(self, run: Run, *, timeout: float, poll: float) -> Run:
        started = time.monotonic()
        while not run.done:
            if time.monotonic() - started > timeout:
                raise LoamzError(status=504, title="Gateway Timeout", detail=f"The run did not finish in {int(timeout)}s")
            time.sleep(poll)
            run = self.get_run(run.id)
        return run

    def runs(
        self,
        *,
        kind: str | None = None,
        state: str | None = None,
        compute: str | None = None,
        limit: int = 50,
    ) -> list[Run]:
        """The workspace's runs, newest first (your own, or everyone's for a workspace admin)."""
        query = {"limit": str(limit)}
        if kind:
            query["kind"] = kind
        if state:
            query["state"] = state
        if compute:
            target = self.compute_id(compute)
            if target:
                query["target"] = target
        found = items(self.client._send("GET", self._path("/runs"), params=query))
        return [Run.from_dict(i) for i in found]

    def run_logs(self, run_id: str) -> tuple[str, str]:
        """What a run printed: ``(stdout, stderr)``."""
        run = self.get_run(run_id)
        return run.stdout, run.stderr

    def cancel(self, run_id: str) -> Run:
        """Stop a run (at once if it has not started, else when its compute next checks in)."""
        return Run.from_dict(obj(self.client._send("POST", self._path(f"/runs/{run_id}/cancel"), json={})))

    def _python_dir(self, entry: str | tuple[str, str]) -> JsonObject:
        """A folder the code may import from: `catalog.schema.volume:folder` (or a `(volume, folder)` pair), as the server wants it."""
        volume, sep, folder = (entry if isinstance(entry, str) else f"{entry[0]}:{entry[1]}").partition(":")
        if not sep:
            raise ValueError(f"{entry!r} is not a folder to import from: write `catalog.schema.volume:folder` (`volume:.` is the whole volume), for example `workspace.files.shared:.`")
        folder = folder.strip("/")
        return {"volume": self.volume_id(volume), "path": "" if folder == "." else folder}

    def _job(
        self,
        file: str | Path | tuple[str, str] | None,
        script: str | None,
        *,
        compute: str | None,
        python_path: Sequence[str | tuple[str, str]],
        inputs: Sequence[str],
        reads: Sequence[str],
        output: str | None,
        table_writes: Sequence[str],
        secrets: Sequence[str] = (),
        title: str | None,
        timeout_s: int | None,
        memory_mb: int | None,
        cpu_millis: int | None,
    ) -> JsonObject:
        """The body of a job (a run, or a schedule's `job`)."""
        job: JsonObject = {}
        name = title
        if file is not None:
            if isinstance(file, tuple):
                job["file"] = {"volume": self.volume_id(file[0]), "path": file[1]}
                name = name or file[1].rsplit("/", 1)[-1]
            else:
                local = Path(file).expanduser()
                if local.is_file():
                    job["script"] = local.read_text(encoding="utf-8")
                    name = name or local.name
                elif ":" in str(file):
                    volume, path = str(file).split(":", 1)
                    job["file"] = {"volume": self.volume_id(volume), "path": path}
                    name = name or path.rsplit("/", 1)[-1]
                else:
                    raise FileNotFoundError(f"{file} is not a file here; for a file in a volume write `catalog.schema.volume:path/to/file.py`")
        elif script is not None:
            job["script"] = script
        else:
            raise ValueError("give a file or a script to run")
        if file is not None and script is not None:
            raise ValueError("give a file or a script, not both")
        job["title"] = name or "Run"
        target = self.compute_id(compute)
        if target:
            job["target"] = target
        if python_path:
            job["python_path"] = [self._python_dir(entry) for entry in python_path]
        if inputs:
            job["inputs"] = [self.securable_id(i) for i in inputs]
        if reads:
            job["reads"] = [self.volume_id(r) for r in reads]
        if output:
            job["output"] = self.volume_id(output)
        if table_writes:
            job["table_writes"] = list(table_writes)
        if secrets:
            job["secrets"] = list(secrets)
        if timeout_s is not None:
            job["timeout_s"] = timeout_s
        if memory_mb is not None:
            job["memory_mb"] = memory_mb
        if cpu_millis is not None:
            job["cpu_millis"] = cpu_millis
        return job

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
        secrets: Sequence[str] = (),
        title: str | None = None,
        timeout_s: int | None = None,
        memory_mb: int | None = None,
        cpu_millis: int | None = None,
    ) -> RunHandle:
        """Run a Python file or script as a job on a compute, and return at once with a handle (``.result()`` waits).

        ``file`` is a file on this machine (its text is sent), or a file in a volume as ``catalog.schema.volume:path/in.py`` or
        a ``(volume, path)`` pair (read by the server as you). ``compute`` is a name or id (default: :meth:`use_compute`).
        ``python_path`` names folders the code may import from (passed to the server as given). ``inputs`` and ``reads`` are tables and volumes (names or ids) the
        code may read, ``output`` the volume its ``/workspace`` is saved to, ``table_writes`` the tables it may write. ``secrets`` are names of the
        workspace's secrets for jobs (see :meth:`secret_names`): inside the job, ``loamz.secret("name")`` is the value.
        """
        body = self._job(
            file,
            script,
            compute=compute,
            python_path=python_path,
            inputs=inputs,
            reads=reads,
            output=output,
            table_writes=table_writes,
            secrets=secrets,
            title=title,
            timeout_s=timeout_s,
            memory_mb=memory_mb,
            cpu_millis=cpu_millis,
        )
        return RunHandle(self, Run.from_dict(obj(self.client._send("POST", self._path("/runs"), json=body))))

    def secret_names(self) -> list[str]:
        """The names of the workspace's secrets for jobs (never their values; admins save them in the console)."""
        return [text(item, "name") for item in items(self.client._send("GET", self._path("/run-secrets")))]

    # ---- schedules --------------------------------------------------------------------------------------------------------

    def schedules(self) -> list[Schedule]:
        """Your schedules (everyone's for a workspace admin)."""
        return [Schedule.from_dict(i) for i in items(self.client._send("GET", self._path("/schedules")))]

    def schedule(
        self,
        name: str,
        *,
        cron: str | None = None,
        every: int | None = None,
        sql: str | None = None,
        file: str | Path | tuple[str, str] | None = None,
        script: str | None = None,
        compute: str | None = None,
        python_path: Sequence[str | tuple[str, str]] = (),
        inputs: Sequence[str] = (),
        reads: Sequence[str] = (),
        output: str | None = None,
        table_writes: Sequence[str] = (),
        secrets: Sequence[str] = (),
        timeout_s: int | None = None,
    ) -> Schedule:
        """Run a SQL statement, or a Python file or script, on a timetable: a UTC ``cron`` or every ``every`` seconds (60 or more).

        A SQL schedule is placed by the server (it has no compute setting); a job takes ``compute`` like :meth:`run`.
        """
        if (cron is None) == (every is None):
            raise ValueError("give a cron expression or every=<seconds>, not both and not neither")
        if sql is not None and (file is not None or script is not None):
            raise ValueError("give a SQL statement or a file or script, not both")
        body: JsonObject = {"name": name}
        if cron is not None:
            body["cron"] = cron
        if every is not None:
            body["interval_seconds"] = every
        if sql is not None:
            if compute is not None:
                raise ValueError("a SQL schedule has no compute setting; the server places it")
            body["sql"] = sql
        else:
            body["job"] = self._job(
                file,
                script,
                compute=compute,
                python_path=python_path,
                inputs=inputs,
                reads=reads,
                output=output,
                table_writes=table_writes,
                secrets=secrets,
                title=name,
                timeout_s=timeout_s,
                memory_mb=None,
                cpu_millis=None,
            )
        return Schedule.from_dict(obj(self.client._send("POST", self._path("/schedules"), json=body)))

    def pause_schedule(self, schedule_id: str) -> None:
        self.client._send("PUT", self._path(f"/schedules/{schedule_id}/pause"), json={})

    def resume_schedule(self, schedule_id: str) -> None:
        self.client._send("PUT", self._path(f"/schedules/{schedule_id}/resume"), json={})

    def run_schedule(self, schedule_id: str) -> RunHandle:
        """Fire a schedule now, once."""
        return RunHandle(self, Run.from_dict(obj(self.client._send("POST", self._path(f"/schedules/{schedule_id}/run"), json={}))))

    def delete_schedule(self, schedule_id: str) -> None:
        self.client._send("DELETE", self._path(f"/schedules/{schedule_id}"))

    # ---- data in ----------------------------------------------------------------------------------------------------------

    def import_from_volume(
        self,
        target: str,
        volume: str,
        path: str,
        *,
        mode: str = "create",
        format: str | None = None,
        wait: bool = True,
    ) -> Run:
        """Bring a CSV or Parquet file that is already in a volume in as a table, run on this workspace's compute.

        ``target`` is ``catalog.schema.table``; ``mode`` is ``create`` (a new table) or ``append``. The server runs a program it
        wrote in a sandbox with no network, which reads the file and writes the table through the catalog. Returns the run (with
        ``rows`` in its output once it succeeded); with ``wait=False`` it returns at once with the run's id.
        """
        body: JsonObject = {"target": target, "volume": self.volume_id(volume), "path": path, "mode": mode}
        if format:
            body["format"] = format
        run = Run.from_dict(obj(self.client._send("POST", self._path("/imports"), json=body)))
        if not wait:
            return run
        run = self._wait(run, timeout=900.0, poll=0.5)
        if run.state != "succeeded":
            raise LoamzError(status=400, title="Import Failed", detail=run.error or run.stderr or "the import failed")
        return run


def _maybe_int(value: JsonValue) -> int | None:
    return value if isinstance(value, int) and not isinstance(value, bool) else None
