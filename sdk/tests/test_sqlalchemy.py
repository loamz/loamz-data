"""The Loamz SQLAlchemy dialect against a fake Data server (httpx's mock transport)."""

import json

import httpx
import pytest

sa = pytest.importorskip("sqlalchemy")

from loamz.sqlalchemy import dbapi  # noqa: E402


def server(seen: list[httpx.Request]):
    def handle(request: httpx.Request) -> httpx.Response:
        seen.append(request)
        path = request.url.path
        assert request.headers["authorization"] == "Bearer bt_person"
        if path.endswith("/securables") and not request.url.params.get("parent_id"):
            return httpx.Response(200, json={"items": [{"id": "c1", "name": "nyc", "kind": "catalog"}]})
        if path.endswith("/securables") and request.url.params["parent_id"] == "c1":
            return httpx.Response(200, json={"items": [{"id": "s1", "name": "main", "kind": "schema"}]})
        if path.endswith("/securables") and request.url.params["parent_id"] == "s1":
            return httpx.Response(200, json={"items": [{"id": "t1", "name": "trips", "kind": "table"}, {"id": "v1", "name": "recent", "kind": "view"}]})
        if path.endswith("/tables/t1"):
            return httpx.Response(200, json={"columns": [{"name": "id", "type": "long", "required": True}, {"name": "fare", "type": "double"}]})
        if path.endswith("/sql/statements"):
            sql = json.loads(request.content)["sql"]
            if "boom" in sql:
                return httpx.Response(200, json={"id": "r1", "state": "failed", "error": "no such table"})
            return httpx.Response(200, json={"id": "r1", "state": "succeeded", "result": {"columns": [{"name": "n", "type": "BIGINT"}, {"name": "label"}], "rows": [[3, "a"], [5, "b"]]}})
        return httpx.Response(404, json={"detail": "not found"})

    return httpx.MockTransport(handle)


def engine(seen):
    return sa.create_engine("loamz://ws1@data.test:8020/?scheme=http", connect_args={"token": "bt_person", "transport": server(seen)})


def test_a_statement_runs_as_the_person_and_rows_come_back():
    seen: list[httpx.Request] = []
    with engine(seen).connect() as conn:
        rows = conn.exec_driver_sql("select 1 where a = ? and b = ?", ("it's", 4)).fetchall()
    assert rows == [(3, "a"), (5, "b")]
    posted = json.loads([r for r in seen if r.url.path.endswith("/sql/statements")][0].content)
    assert posted["sql"] == "select 1 where a = 'it''s' and b = 4", "parameters are written in as literals, quotes doubled"
    assert str(seen[0].url).startswith("http://data.test:8020/api/v1/workspaces/ws1/")


def test_a_failed_statement_says_why():
    with engine([]).connect() as conn, pytest.raises(sa.exc.DBAPIError, match="no such table"):
        conn.exec_driver_sql("select boom")


def test_a_connection_without_a_token_refuses_to_run_anything(monkeypatch):
    monkeypatch.delenv("LOAMZ_TOKEN", raising=False)
    eng = sa.create_engine("loamz://ws1@data.test/?scheme=http", connect_args={"transport": server([])})
    with eng.connect() as conn, pytest.raises(sa.exc.DBAPIError, match="no token"):
        conn.exec_driver_sql("select 1")


def test_the_catalog_is_reflected_as_schemas_of_catalog_dot_schema():
    insp = sa.inspect(engine([]))
    assert insp.get_schema_names() == ["nyc.main"]
    assert insp.get_table_names("nyc.main") == ["trips"]
    assert insp.get_view_names("nyc.main") == ["recent"]
    columns = insp.get_columns("trips", "nyc.main")
    assert [(c["name"], type(c["type"]).__name__, c["nullable"]) for c in columns] == [("id", "BigInteger", False), ("fare", "Float", True)]
    assert insp.has_table("trips", "nyc.main") and not insp.has_table("nope", "nyc.main")


def test_a_schema_with_a_dot_is_written_as_three_names():
    eng = engine([])
    plain = sa.Table("trips", sa.MetaData(), sa.Column("id", sa.BigInteger), schema="nyc.main")
    assert "FROM nyc.main.trips" in str(sa.select(plain.c.id).compile(eng)), "simple names need no quotes: the Data server reads catalog.schema.table"
    odd = sa.Table("Trips", sa.MetaData(), sa.Column("id", sa.BigInteger), schema="NYC.Main")
    assert 'FROM "NYC"."Main"."Trips"' in str(sa.select(odd.c.id).compile(eng)), "each part is quoted on its own when it needs it"


def test_the_dbapi_binds_question_marks_only_outside_quotes():
    assert dbapi._bind("select '?' , ? , \"a?\"", (7,)) == "select '?' , 7 , \"a?\""
    assert dbapi._bind("x ?", (None,)) == "x NULL"


def test_within_a_catalog_schemas_go_by_their_own_names():
    eng = sa.create_engine("loamz://ws1@data.test:8020/?scheme=http&catalog=nyc", connect_args={"token": "bt_person", "transport": server([])})
    insp = sa.inspect(eng)
    assert insp.get_schema_names() == ["main"]
    assert insp.get_table_names("main") == insp.get_table_names("nyc.main") == ["trips"]
    with eng.connect() as conn:
        assert conn.dialect.get_catalog_names(conn) == ["nyc"]


def test_a_waiting_statement_reports_the_run_id_without_resubmitting(monkeypatch):
    # Move only this module's clock so the production waiting limit need not elapse.
    from types import SimpleNamespace

    moments = iter([0, 89.8, 90])
    monkeypatch.setattr(dbapi, "time", SimpleNamespace(monotonic=lambda: next(moments), sleep=lambda _: None))
    requests = []

    def queued(request):
        requests.append(request)
        return httpx.Response(202, json={"id": "run-123", "state": "queued"})

    conn = dbapi.Connection(host="data.test", workspace="ws1", token="bt_person",
                            statement_timeout=90, transport=httpx.MockTransport(queued))
    with pytest.raises(dbapi.OperationalError, match="Follow Loamz run run-123 in Runs"):
        conn.run_statement("select 1")
    assert [request.method for request in requests] == ["POST"]
    assert json.loads(requests[0].content)["wait_s"] == 60


def test_a_timed_out_run_is_terminal():
    def expired(_):
        return httpx.Response(200, json={"id": "r1", "state": "timed_out", "error": "compute timed out"})

    conn = dbapi.Connection(host="data.test", workspace="ws1", token="bt_person", transport=httpx.MockTransport(expired))
    with pytest.raises(dbapi.ProgrammingError, match="compute timed out"):
        conn.run_statement("select 1")
