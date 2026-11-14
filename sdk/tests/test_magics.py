"""The notebook magics: the part that needs no IPython, and the wiring when IPython is there."""

from __future__ import annotations

import pytest
from fake_server import MACHINE, FakeServer

import loamz
from loamz import Client
from loamz._magics import describe_computes, parse_sql, run_sql
from loamz.session import Session


def test_parse_line_magic() -> None:
    call = parse_sql("SELECT * FROM nyc.main.trips LIMIT 5", None)
    assert (call.statement, call.compute, call.limit, call.into) == ("SELECT * FROM nyc.main.trips LIMIT 5", None, 1000, None)


def test_parse_line_magic_options_come_first() -> None:
    call = parse_sql("-c this-machine --limit 20 --into df SELECT 1", None)
    assert (call.statement, call.compute, call.limit, call.into) == ("SELECT 1", "this-machine", 20, "df")


def test_parse_cell_magic_takes_options_from_the_line_and_the_statement_from_the_cell() -> None:
    call = parse_sql("--compute nyc-warehouse --into trips", "\nSELECT *\nFROM nyc.main.trips\n")
    assert (call.statement, call.compute, call.into) == ("SELECT *\nFROM nyc.main.trips", "nyc-warehouse", "trips")


def test_parse_refuses_an_empty_statement_and_stray_words_before_a_cell() -> None:
    with pytest.raises(ValueError):
        parse_sql("", None)
    with pytest.raises(ValueError):
        parse_sql("SELECT 1", "SELECT 2")


def make_session(fake: FakeServer) -> Session:
    session = Session()
    session._client = Client("http://loamz.test", transport=fake.transport)
    return session


def test_run_sql_uses_the_attached_compute(monkeypatch: pytest.MonkeyPatch) -> None:
    for name in ("LOAMZ_WORKSPACE", "LOAMZ_COMPUTE"):
        monkeypatch.delenv(name, raising=False)
    fake = FakeServer()
    session = make_session(fake)
    session.use_compute("this-machine")
    rows = run_sql(session, parse_sql("SELECT 3 AS n", None))
    assert rows.rows == [[3]] and fake.last("POST", "/sql/statements").body["target"] == MACHINE
    listing = describe_computes(session, 0)
    assert "attached: this-machine" in listing and "* this-machine" in listing and "  nyc-warehouse" in listing


def test_the_magics_run_in_ipython(monkeypatch: pytest.MonkeyPatch) -> None:
    pytest.importorskip("IPython")
    pytest.importorskip("pandas")
    from IPython.core.interactiveshell import InteractiveShell

    for name in ("LOAMZ_WORKSPACE", "LOAMZ_COMPUTE"):
        monkeypatch.delenv(name, raising=False)
    fake = FakeServer()
    loamz.workspace._client = Client("http://loamz.test", transport=fake.transport)
    loamz.workspace._handle = None
    try:
        shell = InteractiveShell.instance()
        shell.run_line_magic("load_ext", "loamz")
        assert shell.run_line_magic("loamz_compute", "this-machine") == "attached: this-machine"
        frame = shell.run_line_magic("sql", "--into df SELECT 3 AS n")
        assert frame["n"].tolist() == [3] and shell.user_ns["df"] is frame
        assert fake.last("POST", "/sql/statements").body["target"] == MACHINE
        again = shell.run_cell_magic("sql", "", "SELECT 3 AS n")
        assert again["n"].tolist() == [3]
        with pytest.raises(Exception, match="not found"):
            shell.run_line_magic("loamz_compute", "nope")
    finally:
        loamz.workspace.reset()
        InteractiveShell.clear_instance()
