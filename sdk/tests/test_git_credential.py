"""The git credential helper, against a fake server: no network."""

from __future__ import annotations

import io

import pytest
from fake_server import WS, FakeServer

from loamz import Client, git_credential


@pytest.fixture
def fake(monkeypatch: pytest.MonkeyPatch) -> FakeServer:
    server = FakeServer()
    for name in ("LOAMZ_URL", "LOAMZ_TOKEN", "LOAMZ_TOKEN_FILE", "LOAMZ_COMPUTE"):
        monkeypatch.delenv(name, raising=False)
    monkeypatch.setenv("LOAMZ_WORKSPACE", WS)
    monkeypatch.setattr(git_credential, "Client", lambda: Client("http://loamz.test", token="et_x", transport=server.transport))
    return server


def run(args: list[str], stdin: str) -> str:
    out = io.StringIO()
    assert git_credential.main(args, io.StringIO(stdin), out) == 0
    return out.getvalue()


def test_get_gives_what_was_saved_for_the_host(fake: FakeServer) -> None:
    assert run(["get"], "protocol=https\nhost=GitHub.com\n\n") == "username=ana-dev\npassword=ghp_test\n"
    assert fake.last("GET", "/git-credentials/github.com/secret").auth == "Bearer et_x"


def test_nothing_saved_says_nothing_so_git_asks(fake: FakeServer) -> None:
    assert run(["get"], "protocol=https\nhost=gitlab.com\n\n") == ""


def test_store_erase_and_other_protocols_do_nothing(fake: FakeServer) -> None:
    assert run(["store"], "protocol=https\nhost=github.com\nusername=a\npassword=b\n\n") == ""
    assert run(["erase"], "protocol=https\nhost=github.com\n\n") == ""
    assert run(["get"], "protocol=ssh\nhost=github.com\n\n") == ""
    assert fake.calls == []
