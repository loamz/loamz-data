"""How Superset sees a Loamz connection (its engine-spec plug-in point): catalogs and schemas of their own, as in the Data catalog, so SQL Lab
shows Database, Catalog and Schema. Loaded only inside Superset (entry point `superset.db_engine_specs`)."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from superset.db_engine_specs.base import BaseEngineSpec

if TYPE_CHECKING:
    from sqlalchemy.engine.reflection import Inspector
    from sqlalchemy.engine.url import URL

    from superset.models.core import Database


class LoamzEngineSpec(BaseEngineSpec):
    engine = "loamz"
    engine_name = "Loamz"
    drivers = {"https": "Loamz Data"}
    default_driver = "https"
    supports_catalog = supports_dynamic_catalog = supports_dynamic_schema = True
    # A statement names tables `catalog.schema.table`, so one statement may read several catalogs.
    supports_cross_catalog_queries = True
    # Time grains as Polars SQL writes them: statements run on Polars SQL.
    _time_grain_expressions = {None: "{col}"} | {
        grain: "date_trunc('" + unit + "', CAST({col} AS TIMESTAMP))"
        for grain, unit in (("PT1S", "second"), ("PT1M", "minute"), ("PT1H", "hour"), ("P1D", "day"), ("P1W", "week"), ("P1M", "month"), ("P3M", "quarter"), ("P1Y", "year"))
    }

    @classmethod
    def get_catalog_names(cls, database: Database, inspector: Inspector) -> set[str]:
        with inspector.engine.connect() as conn:
            return set(conn.dialect.get_catalog_names(conn))

    @classmethod
    def get_schema_names(cls, inspector: Inspector) -> set[str]:
        """The schemas of one catalog, by their own names, as Superset asks for them (it then names the catalog on every later call).

        The driver itself answers `catalog.schema` for a connection with no catalog (what a plain SQLAlchemy client wants); Superset would then look for the
        default catalog's `compute` and not find `system.compute`, so its tree could not open a schema. With no catalog named, give the default catalog's.
        """
        with inspector.engine.connect() as conn:
            names = conn.dialect.get_schema_names(conn)
            if getattr(conn.connection, "catalog", None):
                return set(names)
            default = next(iter(sorted(conn.dialect.get_catalog_names(conn))), None)
            prefix = f"{default}."
            return {n[len(prefix) :] for n in names if default and n.startswith(prefix)}

    @classmethod
    def get_default_catalog(cls, database: Database) -> str | None:
        with database.get_inspector() as inspector:
            return next(iter(sorted(cls.get_catalog_names(database, inspector))), None)

    @classmethod
    def adjust_engine_params(
        cls, uri: URL, connect_args: dict[str, Any], catalog: str | None = None, schema: str | None = None
    ) -> tuple[URL, dict[str, Any]]:
        if catalog:
            connect_args = {**connect_args, "catalog": catalog}
        return uri, connect_args
