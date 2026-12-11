"""Read governed Iceberg tables with Polars and import files through PyIceberg."""

from __future__ import annotations

import re
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    import polars as pl
    from pyiceberg.catalog import Catalog

    from loamz.client import WorkspaceHandle
    from loamz.models import TableDescription


def scan(name: str) -> pl.LazyFrame:
    """Scan a catalog.schema.table in the workspace selected by the environment."""
    from loamz import workspace

    return workspace.handle.table(name).scan()


class TableHandle:
    """A table in a specific workspace, under the caller's current credentials."""

    def __init__(self, full_name: str, workspace: WorkspaceHandle) -> None:
        parts = full_name.split(".")
        if len(parts) != 3 or any(re.fullmatch(r"[a-z][a-z0-9_]{0,62}", part) is None for part in parts):
            raise ValueError("use a table name in catalog.schema.table form")
        self.full_name = full_name
        self.catalog, self.schema, self.table_name = parts
        self._workspace = workspace

    def __repr__(self) -> str:
        return f"TableHandle({self.full_name!r})"

    def describe(self) -> TableDescription:
        """Read the table's columns, owner and size without running a query."""
        return self._workspace.describe(self.full_name)

    def _catalog(self) -> Catalog:
        from pyiceberg.catalog import load_catalog

        client = self._workspace.client
        token = client.token
        if not token:
            raise ValueError("a Loamz Data token is required to access the Iceberg catalog")
        return load_catalog(
            self.catalog,
            type="rest",
            uri=f"{client.base_url}/api/v1/workspaces/{self._workspace.id}/iceberg",
            warehouse=self.catalog,
            token=token,
        )

    def scan(self) -> pl.LazyFrame:
        """Build a lazy scan using the catalog's short-lived storage credentials."""
        try:
            import polars as pl
            from polars.io.iceberg import IcebergCatalogConfig

            catalog = IcebergCatalogConfig.from_catalog(self._catalog())
        except ImportError as error:
            raise ImportError("install loamz[polars] to read Iceberg tables") from error
        return pl.scan_iceberg(f"{self.schema}.{self.table_name}", catalog=catalog)

    def import_file(self, path: str | Path, *, format: str | None = None, append: bool = False) -> int:
        """Create a table from a local CSV or Parquet file, or append to an existing table."""
        file = Path(path)
        if not file.is_file():
            raise FileNotFoundError(f"{file} is not a file")
        kind = (format or file.suffix.lstrip(".")).lower()
        if kind not in ("csv", "parquet"):
            raise ValueError("format must be csv or parquet")
        try:
            import polars as pl

            catalog = self._catalog()
        except ImportError as error:
            raise ImportError("install loamz[polars] to import a local file") from error

        data = pl.read_csv(file) if kind == "csv" else pl.read_parquet(file)
        # The oldest Arrow compatibility level uses Arrow strings rather than string views.
        arrow = data.to_arrow(compat_level=pl.CompatLevel.oldest())
        identifier = (self.schema, self.table_name)
        if append:
            catalog.load_table(identifier).append(arrow)
        else:
            if not catalog.namespace_exists(self.schema):
                catalog.create_namespace(self.schema)
            with catalog.create_table_transaction(identifier, schema=arrow.schema) as transaction:
                transaction.append(arrow)
        return data.height
