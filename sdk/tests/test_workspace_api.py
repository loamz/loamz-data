"""Compute, runs, schedules and describe, against a fake server: no network."""

from __future__ import annotations

from pathlib import Path

import pytest
from fake_server import CODE, MACHINE, NYC, OUT, TRIPS, WAREHOUSE, WS, FakeServer

import loamz
from loamz import Client, LoamzError


@pytest.fixture(autouse=True)
def clean_env(monkeypatch: pytest.MonkeyPatch) -> None:
    for name in ("LOAMZ_URL", "LOAMZ_TOKEN", "LOAMZ_TOKEN_FILE", "LOAMZ_WORKSPACE", "LOAMZ_COMPUTE"):
        monkeypatch.delenv(name, raising=False)
    loamz.workspace.reset()


def make(fake: FakeServer, **kwargs: str) -> Client:
    return Client("http://loamz.test", transport=fake.transport, **kwargs)


def test_token_file_is_read_again_on_every_request(tmp_path: Path) -> None:
    fake = FakeServer()
    token_file = tmp_path / "token"
    token_file.write_text("et_first\n")
    client = make(fake, token_file=str(token_file))
    client.me()
    token_file.write_text("et_second\n")  # the editor renews it
    client.me()
    assert [c.auth for c in fake.calls] == ["Bearer et_first", "Bearer et_second"]


def test_environment_names_the_url_token_workspace_and_compute(monkeypatch: pytest.MonkeyPatch) -> None:
    fake = FakeServer()
    monkeypatch.setenv("LOAMZ_TOKEN", "t")
    monkeypatch.setenv("LOAMZ_WORKSPACE", "Main")
    monkeypatch.setenv("LOAMZ_COMPUTE", "this-machine")
    client = make(fake)
    ws = client.workspace()
    assert ws.id == WS and ws.compute == "this-machine"
    ws.sql("SELECT 1")
    assert fake.last("POST", "/sql/statements").body["target"] == MACHINE
    assert fake.last("POST", "/sql/statements").auth == "Bearer t"


def test_without_a_workspace_named_the_first_one_that_is_not_personal() -> None:
    assert make(FakeServer()).workspace().name == "Main"


def test_sql_compute_argument_beats_the_default_and_unknown_compute_is_refused() -> None:
    fake = FakeServer()
    ws = make(fake).workspace("Main")
    ws.use_compute("this-machine")
    ws.sql("SELECT 1", compute="nyc-warehouse")
    assert fake.last("POST", "/sql/statements").body["target"] == WAREHOUSE
    with pytest.raises(LoamzError) as e:
        ws.sql("SELECT 1", compute="nope")
    assert e.value.status == 404


def test_sql_without_a_compute_lets_the_server_choose() -> None:
    fake = FakeServer()
    rows = make(fake).workspace("Main").sql("SELECT 3 AS n")
    assert "target" not in fake.last("POST", "/sql/statements").body
    assert rows.columns == ["n"] and rows.rows == [[3]]


def test_sql_waits_for_a_running_statement_and_a_timed_out_one_does_not_hang() -> None:
    fake = FakeServer(run_states=["running", "running", "succeeded"])
    assert len(make(fake).workspace("Main").sql("SELECT 3")) == 1
    slow = FakeServer(run_states=["running", "timed_out"], run_error="took too long")
    with pytest.raises(LoamzError) as e:
        make(slow).workspace("Main").sql("SELECT 3")
    assert "took too long" in e.value.detail


def test_computes_with_their_state_and_start_stop() -> None:
    fake = FakeServer()
    ws = make(fake).workspace("Main")
    found = {c.name: c for c in ws.computes()}
    assert found["this-machine"].state(0) == "running"
    assert found["nyc-warehouse"].state(0) == "stopped"
    ws.start_compute("nyc-warehouse")
    ws.stop_compute("nyc-warehouse")
    assert fake.last("POST", "/start").path.endswith(f"/compute/targets/{WAREHOUSE}/start")
    assert fake.last("POST", "/stop").path.endswith(f"/compute/targets/{WAREHOUSE}/stop")


def test_run_a_local_file_with_everything_resolved(tmp_path: Path) -> None:
    fake = FakeServer(run_states=["running", "succeeded"])
    script = tmp_path / "daily.py"
    script.write_text("print('hello')\n")
    ws = make(fake).workspace("Main")
    handle = ws.run(
        script,
        compute="this-machine",
        python_path=["nyc.main.code:common"],
        inputs=["nyc.main.trips"],
        reads=["nyc.main.code"],
        output="nyc.main.results",
        table_writes=["nyc.main.summary"],
        timeout_s=60,
    )
    body = fake.last("POST", "/runs").body
    assert body == {
        "script": "print('hello')\n",
        "title": "daily.py",
        "target": MACHINE,
        "python_path": [{"volume": CODE, "path": "common"}],
        "inputs": [TRIPS],
        "reads": [CODE],
        "output": OUT,
        "table_writes": ["nyc.main.summary"],
        "timeout_s": 60,
    }
    assert handle.state == "queued"
    run = handle.result(poll=0)
    assert run.state == "succeeded" and run.stdout == "hello\n"
    assert handle.logs() == ("hello\n", "")


def test_run_a_file_in_a_volume() -> None:
    fake = FakeServer()
    ws = make(fake).workspace("Main")
    ws.run("nyc.main.code:etl/daily.py", output="nyc.main.results")
    assert fake.last("POST", "/runs").body["file"] == {"volume": CODE, "path": "etl/daily.py"}
    ws.run(("nyc.main.code", "x.py"), output="nyc.main.results")
    assert fake.last("POST", "/runs").body["file"] == {"volume": CODE, "path": "x.py"}


def test_run_needs_a_file_or_a_script_and_a_missing_local_file_is_named() -> None:
    ws = make(FakeServer()).workspace("Main")
    with pytest.raises(ValueError):
        ws.run()
    with pytest.raises(FileNotFoundError):
        ws.run("no/such/file.py")


def test_a_failed_run_raises_with_the_last_line_of_its_errors() -> None:
    fake = FakeServer(run_states=["failed"], run_stderr="Traceback...\nValueError: bad column\n")
    handle = make(fake).workspace("Main").run(script="x", output="nyc.main.results")
    with pytest.raises(LoamzError) as e:
        handle.result(poll=0)
    assert e.value.detail == "ValueError: bad column"
    assert handle.wait(poll=0).state == "failed"


def test_cancel_and_runs_listing_with_filters() -> None:
    fake = FakeServer()
    ws = make(fake).workspace("Main")
    assert ws.cancel("rrrrrrrr-0000-0000-0000-000000000001").state == "cancelled"
    found = ws.runs(kind="job", state="failed", compute="this-machine", limit=5)
    assert [r.state for r in found] == ["succeeded", "failed"]
    assert fake.last("GET", "/runs").query == {"limit": "5", "kind": "job", "state": "failed", "target": MACHINE}


def test_schedules_cron_interval_sql_and_file_job() -> None:
    fake = FakeServer()
    ws = make(fake).workspace("Main")
    assert ws.schedules()[0].name == "nightly"
    ws.schedule("nightly", cron="0 2 * * *", sql="SELECT 1")
    assert fake.last("POST", "/schedules").body == {"name": "nightly", "cron": "0 2 * * *", "sql": "SELECT 1"}
    ws.schedule("hourly", every=3600, file="nyc.main.code:etl/daily.py", compute="this-machine", output="nyc.main.results", python_path=["nyc.main.code:common"])
    assert fake.last("POST", "/schedules").body == {
        "name": "hourly",
        "interval_seconds": 3600,
        "job": {"file": {"volume": CODE, "path": "etl/daily.py"}, "title": "hourly", "target": MACHINE, "python_path": [{"volume": CODE, "path": "common"}], "output": OUT},
    }
    sid = "ssssssss-0000-0000-0000-000000000001"
    ws.pause_schedule(sid)
    ws.resume_schedule(sid)
    assert ws.run_schedule(sid).state == "queued"
    ws.delete_schedule(sid)
    assert [c.method for c in fake.calls if "/schedules/" in c.path] == ["PUT", "PUT", "POST", "DELETE"]


def test_schedule_arguments_are_checked_before_anything_is_sent() -> None:
    fake = FakeServer()
    ws = make(fake).workspace("Main")
    with pytest.raises(ValueError):
        ws.schedule("x", sql="SELECT 1")  # no timetable
    with pytest.raises(ValueError):
        ws.schedule("x", cron="* * * * *", every=60, sql="SELECT 1")
    with pytest.raises(ValueError):
        ws.schedule("x", cron="* * * * *", sql="SELECT 1", script="print()")
    with pytest.raises(ValueError):
        ws.schedule("x", cron="* * * * *", sql="SELECT 1", compute="this-machine")
    assert not fake.bodies("POST", "/schedules")


def test_describe_joins_the_table_its_stats_and_its_owner() -> None:
    d = make(FakeServer()).workspace("Main").table("nyc.main.trips").describe()
    assert (d.owner, d.records, d.data_files, d.size_bytes, d.snapshots) == ("ana-sub", 300, 1, 5400, 2)
    assert [(c.name, c.type, c.required, c.nulls, c.max) for c in d.columns] == [
        ("trip_id", "long", True, 0, "299"),
        ("fare", "double", False, 2, "33.6"),
    ]
    assert "trip_id  long" in str(d)


def test_describe_without_the_right_to_read_stats_still_answers() -> None:
    d = make(FakeServer(stats_status=403)).workspace("Main").describe("nyc.main.trips")
    assert d.columns[0].values is None and d.records == 300


def test_a_name_that_is_not_there_is_a_404() -> None:
    with pytest.raises(LoamzError) as e:
        make(FakeServer()).workspace("Main").describe("nyc.main.nothing")
    assert e.value.status == 404


def test_the_default_session_uses_the_environment(monkeypatch: pytest.MonkeyPatch) -> None:
    fake = FakeServer()
    monkeypatch.setattr("loamz.session.Client", lambda: make(fake))
    monkeypatch.setenv("LOAMZ_COMPUTE", "nyc-warehouse")
    assert loamz.workspace.name == "Main"
    assert loamz.workspace.compute == "nyc-warehouse"
    assert len(loamz.sql("SELECT 3 AS n")) == 1
    assert fake.last("POST", "/sql/statements").body["target"] == WAREHOUSE
    assert loamz.workspace.whoami().email == "ana@acme.test"
    assert [c.name for c in loamz.computes()] == ["this-machine", "nyc-warehouse"]
    loamz.workspace.use_compute("this-machine")
    loamz.sql("SELECT 3 AS n")
    assert fake.last("POST", "/sql/statements").body["target"] == MACHINE
    assert NYC  # the catalog fixture is used by the lookups above


def test_python_path_needs_a_volume_and_a_folder() -> None:
    ws = make(FakeServer(run_states=["succeeded"])).workspace("Main")
    with pytest.raises(ValueError, match="catalog.schema.volume:folder"):
        ws.run(script="print(1)", python_path=["common"])


def test_python_path_of_a_whole_volume() -> None:
    fake = FakeServer(run_states=["succeeded"])
    make(fake).workspace("Main").run(script="print(1)", python_path=["nyc.main.code:."])
    assert fake.last("POST", "/runs").body["python_path"] == [{"volume": CODE, "path": ""}]
