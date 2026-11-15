"""The command line, against a fake server: no network."""

from __future__ import annotations

import json
from pathlib import Path

import pytest
from fake_server import CODE, MACHINE, FakeServer

from loamz import Client, cli


def use(monkeypatch: pytest.MonkeyPatch, server: FakeServer) -> None:
    monkeypatch.setattr(cli, "Client", lambda base_url=None, token=None: Client("http://loamz.test", token=token, transport=server.transport))


@pytest.fixture
def fake(monkeypatch: pytest.MonkeyPatch) -> FakeServer:
    server = FakeServer()
    for name in ("LOAMZ_URL", "LOAMZ_TOKEN", "LOAMZ_TOKEN_FILE", "LOAMZ_WORKSPACE", "LOAMZ_COMPUTE"):
        monkeypatch.delenv(name, raising=False)
    use(monkeypatch, server)
    return server


def test_compute_ls(fake: FakeServer, capsys: pytest.CaptureFixture[str]) -> None:
    assert cli.main(["compute", "ls"]) == 0
    out = capsys.readouterr().out
    assert "this-machine" in out and "running" in out and "nyc-warehouse" in out and "stopped" in out
    assert cli.main(["compute", "ls", "--json"]) == 0
    assert {c["name"]: c["state"] for c in json.loads(capsys.readouterr().out)} == {"this-machine": "running", "nyc-warehouse": "stopped"}


def test_compute_start_and_stop(fake: FakeServer) -> None:
    assert cli.main(["compute", "start", "nyc-warehouse"]) == 0
    assert cli.main(["compute", "stop", "nyc-warehouse"]) == 0
    assert [c.path.rsplit("/", 1)[-1] for c in fake.calls if c.method == "POST"] == ["start", "stop"]


def test_sql_uses_the_compute_option(fake: FakeServer, capsys: pytest.CaptureFixture[str]) -> None:
    assert cli.main(["sql", "SELECT 3 AS n", "--compute", "this-machine"]) == 0
    assert fake.last("POST", "/sql/statements").body["target"] == MACHINE
    assert "(1 rows)" in capsys.readouterr().out


def test_run_follow_prints_output(fake: FakeServer, tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    script = tmp_path / "daily.py"
    script.write_text("print('hello')\n")
    assert cli.main(["run", str(script), "-c", "this-machine", "--python-path", "nyc.main.code:common", "--output", "nyc.main.results", "--follow"]) == 0
    assert capsys.readouterr().out == "hello\n"
    body = fake.last("POST", "/runs").body
    assert body["target"] == MACHINE and body["python_path"] == [{"volume": CODE, "path": "common"}]


def test_run_follow_exits_1_when_the_run_fails(monkeypatch: pytest.MonkeyPatch, tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    for name in ("LOAMZ_URL", "LOAMZ_TOKEN", "LOAMZ_TOKEN_FILE", "LOAMZ_WORKSPACE", "LOAMZ_COMPUTE"):
        monkeypatch.delenv(name, raising=False)
    use(monkeypatch, FakeServer(run_states=["failed"], run_stderr="ValueError: bad\n", run_error="the program exited with 1"))
    script = tmp_path / "daily.py"
    script.write_text("print('hello')\n")
    assert cli.main(["run", str(script), "--output", "nyc.main.results", "--follow"]) == 1
    err = capsys.readouterr().err
    assert "ValueError: bad" in err and "failed" in err


def test_run_without_follow_returns_at_once(fake: FakeServer, tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    script = tmp_path / "x.py"
    script.write_text("pass\n")
    assert cli.main(["run", str(script), "--output", "nyc.main.results"]) == 0
    assert capsys.readouterr().out.startswith("run rrrrrrrr-0000-0000-0000-000000000001 queued")


def test_runs_and_logs_and_cancel(fake: FakeServer, capsys: pytest.CaptureFixture[str]) -> None:
    assert cli.main(["runs", "--state", "failed", "--limit", "3"]) == 0
    assert "failed" in capsys.readouterr().out
    assert fake.last("GET", "/runs").query["state"] == "failed"
    assert cli.main(["logs", "rrrrrrrr-0000-0000-0000-000000000001"]) == 0
    assert capsys.readouterr().out == "hello\n"
    assert cli.main(["cancel", "rrrrrrrr-0000-0000-0000-000000000001"]) == 0
    assert "cancelled" in capsys.readouterr().out


def test_describe(fake: FakeServer, capsys: pytest.CaptureFixture[str]) -> None:
    assert cli.main(["describe", "nyc.main.trips"]) == 0
    out = capsys.readouterr().out
    assert "trip_id" in out and "double" in out and "300 rows" in out
    assert cli.main(["describe", "nyc.main.trips", "--json"]) == 0
    assert json.loads(capsys.readouterr().out)["columns"][1]["name"] == "fare"
    assert cli.main(["describe", "trips"]) == 1


def test_schedule_commands(fake: FakeServer, capsys: pytest.CaptureFixture[str]) -> None:
    assert cli.main(["schedule", "ls"]) == 0
    assert "nightly" in capsys.readouterr().out
    assert cli.main(["schedule", "create", "nightly", "--cron", "0 2 * * *", "--sql", "SELECT 1"]) == 0
    assert fake.last("POST", "/schedules").body["sql"] == "SELECT 1"
    sid = "ssssssss-0000-0000-0000-000000000001"
    for verb in ("pause", "resume", "run", "rm"):
        assert cli.main(["schedule", verb, sid]) == 0
    capsys.readouterr()
    assert cli.main(["schedule", "create", "bad", "--sql", "SELECT 1"]) == 1  # no timetable
    assert "cron" in capsys.readouterr().err


def test_errors_are_a_message_not_a_traceback(fake: FakeServer, capsys: pytest.CaptureFixture[str]) -> None:
    assert cli.main(["compute", "start", "nope"]) == 1
    assert "not found" in capsys.readouterr().err.lower()


def test_secrets_are_listed_by_name_and_a_run_names_the_ones_it_needs(fake: FakeServer, tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    assert cli.main(["secrets"]) == 0
    assert capsys.readouterr().out.strip() == "pg_password"
    script = tmp_path / "x.py"
    script.write_text("pass\n")
    assert cli.main(["run", str(script), "--output", "nyc.main.results", "--secret", "pg_password"]) == 0
    assert fake.last("POST", "/runs").body["secrets"] == ["pg_password"]


def test_a_job_reads_its_secret_from_the_environment(monkeypatch: pytest.MonkeyPatch) -> None:
    import loamz

    monkeypatch.setenv("LOAMZ_SECRET_PG_PASSWORD", "hunter2")
    assert loamz.secret("pg_password") == "hunter2"
    with pytest.raises(KeyError, match="secrets=\\['other'\\]"):
        loamz.secret("other")
