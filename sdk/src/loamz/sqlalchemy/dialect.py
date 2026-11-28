"""The ``loamz`` SQLAlchemy dialect (proposal 0019). Names are ``catalog.schema.table``. A connection with a catalog (Superset's catalog dropdown) lists
that catalog's schemas by their own names; without one a schema is shown as ``catalog.schema``. Either is written back as ``"catalog"."schema"."table"``."""

from __future__ import annotations

from typing import Any

from sqlalchemy import types as sqltypes
from sqlalchemy.engine import default, url as sa_url
from sqlalchemy.sql import compiler

from loamz.sqlalchemy import dbapi

_TYPES: dict[str, Any] = {
    "long": sqltypes.BigInteger,
    "bigint": sqltypes.BigInteger,
    "int": sqltypes.Integer,
    "integer": sqltypes.Integer,
    "double": sqltypes.Float,
    "float": sqltypes.Float,
    "boolean": sqltypes.Boolean,
    "date": sqltypes.Date,
    "timestamp": sqltypes.DateTime,
    "timestamptz": sqltypes.DateTime,
    "string": sqltypes.String,
    "binary": sqltypes.LargeBinary,
}


def _type(name: object) -> Any:
    kind = str(name).lower()
    if kind.startswith("decimal"):
        return sqltypes.Numeric()
    return _TYPES.get(kind, sqltypes.String)()


class LoamzIdentifierPreparer(compiler.IdentifierPreparer):
    def quote_schema(self, schema: str, force: Any = None) -> str:  # noqa: ARG002
        return ".".join(self.quote(part) for part in schema.split("."))


class LoamzDialect(default.DefaultDialect):
    name = "loamz"
    driver = "https"
    supports_alter = False
    supports_native_boolean = True
    supports_statement_cache = True
    supports_sane_rowcount = False
    supports_sane_multi_rowcount = False
    returns_unicode_strings = True
    preparer = LoamzIdentifierPreparer
    default_paramstyle = "qmark"

    @classmethod
    def dbapi(cls) -> Any:  # SQLAlchemy 1.4
        return dbapi

    @classmethod
    def import_dbapi(cls) -> Any:  # SQLAlchemy 2.x
        return dbapi

    def create_connect_args(self, url: sa_url.URL) -> tuple[list[Any], dict[str, Any]]:
        if not url.username or not url.host:
            raise ValueError("a Loamz connection is loamz://<workspace id>@<host>[:port]/?scheme=https")
        host = f"{url.host}:{url.port}" if url.port else url.host
        args = {"host": host, "workspace": url.username, "scheme": str(url.query.get("scheme", "https"))}
        for option in ("compute", "catalog"):
            if url.query.get(option):
                args[option] = str(url.query[option])
        return [], args

    def do_ping(self, dbapi_connection: Any) -> bool:
        return True  # a connection holds nothing open; the token travels with each request

    def get_isolation_level(self, dbapi_connection: Any) -> str:
        return "AUTOCOMMIT"

    # ---- reflection, from the catalog the person may see
    def get_catalog_names(self, connection: Any, **kw: Any) -> list[str]:
        # Superset lists them while a connection is being set up, by no person: there is nothing to see then.
        if not connection.connection.signed_in:
            return []
        return sorted(c["name"] for c in connection.connection.catalog_children() if c.get("kind") == "catalog")

    def _schemas(self, connection: Any) -> dict[str, str]:
        """Every schema the person sees, by `catalog.schema`, and by its own name too within the connection's catalog."""
        raw = connection.connection
        current = raw.catalog
        found: dict[str, str] = {}
        if not raw.signed_in:
            return found
        for catalog in raw.catalog_children():
            if catalog.get("kind") != "catalog":
                continue
            for schema in raw.catalog_children(catalog["id"]):
                if schema.get("kind") == "schema":
                    found[f"{catalog['name']}.{schema['name']}"] = schema["id"]
                    if catalog["name"] == current:
                        found[schema["name"]] = schema["id"]
        return found

    def get_schema_names(self, connection: Any, **kw: Any) -> list[str]:
        within = bool(connection.connection.catalog)
        return sorted(name for name in self._schemas(connection) if ("." not in name) == within)

    def get_table_names(self, connection: Any, schema: str | None = None, **kw: Any) -> list[str]:
        schemas = self._schemas(connection)
        if not schema or schema not in schemas:
            return []
        return sorted(t["name"] for t in connection.connection.catalog_children(schemas[schema]) if t.get("kind") == "table")

    def get_view_names(self, connection: Any, schema: str | None = None, **kw: Any) -> list[str]:
        schemas = self._schemas(connection)
        if not schema or schema not in schemas:
            return []
        return sorted(t["name"] for t in connection.connection.catalog_children(schemas[schema]) if t.get("kind") == "view")

    def has_table(self, connection: Any, table_name: str, schema: str | None = None, **kw: Any) -> bool:
        return table_name in self.get_table_names(connection, schema) or table_name in self.get_view_names(connection, schema)

    def get_columns(self, connection: Any, table_name: str, schema: str | None = None, **kw: Any) -> list[dict[str, Any]]:
        schemas = self._schemas(connection)
        raw = connection.connection
        for t in raw.catalog_children(schemas.get(schema or "", "")) if schema in schemas else []:
            if t.get("name") == table_name:
                return [
                    {"name": c["name"], "type": _type(c.get("type")), "nullable": not c.get("required", False), "default": None}
                    for c in raw.table_columns(t["id"])
                ]
        return []

    def get_pk_constraint(self, connection: Any, table_name: str, schema: str | None = None, **kw: Any) -> dict[str, Any]:
        return {"constrained_columns": [], "name": None}

    def get_foreign_keys(self, connection: Any, table_name: str, schema: str | None = None, **kw: Any) -> list[Any]:
        return []

    def get_indexes(self, connection: Any, table_name: str, schema: str | None = None, **kw: Any) -> list[Any]:
        return []
