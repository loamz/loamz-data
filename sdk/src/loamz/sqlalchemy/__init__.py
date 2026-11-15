"""A SQLAlchemy dialect for Loamz SQL (proposal 0019): ``loamz://<workspace>@<host>:<port>/?scheme=https``.

Every statement goes to the Data server's ``/sql/statements`` as the person whose token the connection is given, so a BI tool (Superset)
runs each chart under the viewer's own rights and row rules. Needs ``pip install loamz[sqlalchemy]``.
"""

from loamz.sqlalchemy.dialect import LoamzDialect

__all__ = ["LoamzDialect"]
