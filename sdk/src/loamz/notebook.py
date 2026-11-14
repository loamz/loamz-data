"""Notebook magics: ``%sql``, ``%%sql`` and ``%loamz_compute``. Load them with ``%load_ext loamz`` (needs IPython: ``pip install loamz[notebook]``)."""

from __future__ import annotations

import time

try:
    from IPython.core.interactiveshell import InteractiveShell
    from IPython.core.magic import Magics, line_cell_magic, line_magic, magics_class
except ImportError as e:  # pragma: no cover - only without IPython
    raise ImportError("the notebook magics need IPython. Install it with: pip install loamz[notebook]") from e

from loamz import workspace
from loamz._magics import describe_computes, parse_sql, run_sql
from loamz.sql import Rows


def _show(rows: Rows) -> object:
    """A DataFrame when pandas is there, else the rows."""
    try:
        return rows.to_pandas()
    except ImportError:
        return rows


@magics_class
class LoamzMagics(Magics):
    """SQL on the attached compute, and choosing the compute."""

    @line_cell_magic
    def sql(self, line: str = "", cell: str | None = None) -> object:
        """Run a SQL statement on the attached compute and show a DataFrame: ``%sql SELECT 1`` or ``%%sql`` with the statement below."""
        call = parse_sql(line, cell)
        shown = _show(run_sql(workspace, call))
        if call.into and self.shell is not None:
            self.shell.user_ns[call.into] = shown
        return shown

    @line_magic
    def loamz_compute(self, line: str = "") -> str | None:
        """``%loamz_compute NAME`` attaches a compute; with no name it lists them and marks the attached one."""
        name = line.strip()
        if name:
            workspace.handle.compute_id(name)  # refuses a name that is not there
            workspace.use_compute(name)
            return f"attached: {name}"
        return describe_computes(workspace, int(time.time() * 1000))


def load_ipython_extension(ipython: InteractiveShell) -> None:
    ipython.register_magics(LoamzMagics)
