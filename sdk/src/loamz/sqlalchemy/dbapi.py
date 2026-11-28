"""A minimal DB-API 2.0 over the Data server's SQL statements and catalog (proposal 0019)."""

from __future__ import annotations

import os
import time
from typing import Any

import httpx

apilevel = "2.0"
threadsafety = 1
paramstyle = "qmark"


class Error(Exception):
    """Base of the DB-API errors."""


class DatabaseError(Error):
    pass


class OperationalError(DatabaseError):
    pass


class ProgrammingError(DatabaseError):
    pass


def _literal(value: object) -> str:
    if value is None:
        return "NULL"
    if isinstance(value, bool):
        return "TRUE" if value else "FALSE"
    if isinstance(value, (int, float)):
        return repr(value)
    return "'" + str(value).replace("'", "''") + "'"


def _bind(sql: str, params: Any) -> str:
    """Puts parameters into the statement as literals, the way the Data server (one plain query, no parameters) takes them."""
    if not params:
        return sql
    values = list(params)
    out: list[str] = []
    quote = ""
    for ch in sql:
        if quote:
            out.append(ch)
            if ch == quote:
                quote = ""
        elif ch in "'\"":
            quote = ch
            out.append(ch)
        elif ch == "?" and values:
            out.append(_literal(values.pop(0)))
        else:
            out.append(ch)
    return "".join(out)


class Connection:
    """One connection: a workspace, and the token of the person it speaks for. Nothing is sent until a statement runs."""

    def __init__(
        self,
        *,
        host: str,
        workspace: str,
        scheme: str = "https",
        compute: str | None = None,
        catalog: str | None = None,
        token: str | None = None,
        timeout: float = 120.0,
        statement_timeout: float = 600.0,
        transport: httpx.BaseTransport | None = None,
    ) -> None:
        self.workspace = workspace
        self._compute = compute  # the compute this connection runs on (none: the workspace picks one)
        self.catalog = catalog  # the catalog a schema name is looked for in (none: schemas are named `catalog.schema`)
        self._statement_timeout = statement_timeout
        self._timeout = timeout
        self._token = token if token is not None else os.environ.get("LOAMZ_TOKEN")
        self._http = httpx.Client(base_url=f"{scheme}://{host}", timeout=timeout, transport=transport)

    @property
    def signed_in(self) -> bool:
        """Whether the connection speaks for a person: without one it sees nothing and runs nothing."""
        return bool(self._token)

    # ---- DB-API
    def cursor(self) -> Cursor:
        return Cursor(self)

    def commit(self) -> None:
        return None

    def rollback(self) -> None:
        return None

    def close(self) -> None:
        self._http.close()

    # ---- what the Data server says
    def _call(self, method: str, path: str, **kw: Any) -> Any:
        if not self._token:
            raise OperationalError("this connection has no token: it can only be used for a request of a signed-in person")
        reply = self._http.request(method, f"/api/v1/workspaces/{self.workspace}{path}", headers={"Authorization": f"Bearer {self._token}"}, **kw)
        if reply.status_code >= 400:
            try:
                detail = reply.json().get("detail") or reply.text
            except ValueError:
                detail = reply.text
            raise ProgrammingError(str(detail)[:500])
        return reply.json() if reply.content else {}

    def run_statement(self, sql: str, limit: int = 100000) -> tuple[list[tuple[str, str]], list[list[Any]]]:
        deadline = time.monotonic() + self._statement_timeout
        wait_s = min(60, max(0, int(self._statement_timeout) - 1))
        request = {"sql": sql, "limit": limit, "wait_s": wait_s}
        if self._compute:
            request["target"] = self._compute
        try:
            run = self._call("POST", "/sql/statements", json=request, timeout=min(self._timeout, self._statement_timeout))
        except httpx.TimeoutException as error:
            raise OperationalError("Loamz did not confirm the statement. Check Runs before retrying.") from error
        while run.get("state") not in ("succeeded", "failed", "cancelled", "timed_out"):
            run_id = run["id"]
            waiting = f"Stopped waiting in Superset. Follow Loamz run {run_id} in Runs."
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise OperationalError(waiting)
            time.sleep(min(0.5, remaining))
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise OperationalError(waiting)
            try:
                run = self._call("GET", f"/runs/{run_id}", timeout=min(self._timeout, remaining))
            except httpx.TimeoutException as error:
                raise OperationalError(waiting) from error
        if run["state"] != "succeeded":
            raise ProgrammingError(run.get("error") or f"the statement ended {run['state']}")
        result = run.get("result") or {}
        columns = [(c["name"], str(c.get("type", "VARCHAR"))) if isinstance(c, dict) else (str(c), "VARCHAR") for c in result.get("columns") or []]
        return columns, [list(r) for r in result.get("rows") or []]

    def catalog_children(self, parent: str = "") -> list[dict[str, Any]]:
        found = self._call("GET", "/securables", params={"parent_id": parent} if parent else None)
        return list(found.get("items", []))

    def table_columns(self, table_id: str) -> list[dict[str, Any]]:
        return list(self._call("GET", f"/tables/{table_id}").get("columns", []))


class Cursor:
    arraysize = 1000

    def __init__(self, connection: Connection) -> None:
        self._connection = connection
        self.description: list[tuple[Any, ...]] | None = None
        self.rowcount = -1
        self._rows: list[list[Any]] = []
        self._at = 0

    def execute(self, operation: str, parameters: Any = None) -> Cursor:
        columns, rows = self._connection.run_statement(_bind(operation, parameters))
        self.description = [(name, kind, None, None, None, None, True) for name, kind in columns]
        self._rows, self._at, self.rowcount = rows, 0, len(rows)
        return self

    def executemany(self, operation: str, seq: Any) -> Cursor:
        raise ProgrammingError("Loamz SQL runs one statement at a time")

    def fetchone(self) -> tuple[Any, ...] | None:
        if self._at >= len(self._rows):
            return None
        self._at += 1
        return tuple(self._rows[self._at - 1])

    def fetchmany(self, size: int | None = None) -> list[tuple[Any, ...]]:
        size = size or self.arraysize
        chunk = self._rows[self._at : self._at + size]
        self._at += len(chunk)
        return [tuple(r) for r in chunk]

    def fetchall(self) -> list[tuple[Any, ...]]:
        chunk = self._rows[self._at :]
        self._at = len(self._rows)
        return [tuple(r) for r in chunk]

    def close(self) -> None:
        self._rows = []

    def setinputsizes(self, sizes: Any) -> None:
        return None

    def setoutputsize(self, size: Any, column: Any = None) -> None:
        return None


def connect(**kwargs: Any) -> Connection:
    return Connection(**kwargs)
