import os
import uuid
from pathlib import Path

import pytest

import loamz
from loamz import Client


@pytest.mark.parametrize("name", ["nyc..trips", "nyc.main.trips.other", "nyc.main.a/b", "nyc.main./a"])
def test_table_name_must_be_three_catalog_names(name: str) -> None:
    with Client() as client, pytest.raises(ValueError, match="catalog.schema.table"):
        loamz.TableHandle(name, loamz.WorkspaceHandle("workspace", client=client))


def test_polars_reads_a_table_written_by_pyiceberg(
    base_url: str, ana_token: str, tmp_path: Path, monkeypatch: pytest.MonkeyPatch,
) -> None:
    import polars as pl

    monkeypatch.setenv("LOAMZ_URL", base_url)
    monkeypatch.setenv("LOAMZ_TOKEN", ana_token)
    monkeypatch.setenv("LOAMZ_WORKSPACE", "Main")
    loamz.workspace.reset()
    try:
        name = f"nyc.main.imp_{uuid.uuid4().hex[:8]}"
        table = loamz.workspace.handle.table(name)
        csv = tmp_path / "pets.csv"
        csv.write_text("id,name\n1,Rex\n2,Mia\n")
        assert table.import_file(csv) == 2
        parquet = tmp_path / "more.parquet"
        pl.DataFrame({"id": [3], "name": ["Bo"]}).write_parquet(parquet)
        assert table.import_file(parquet, append=True) == 1

        lazy = loamz.polars.scan(name)
        assert isinstance(lazy, pl.LazyFrame)
        assert lazy.filter(pl.col("id") > 1).select("name").sort("name").collect().rows() == [
            ("Bo",),
            ("Mia",),
        ]
    finally:
        loamz.workspace.reset()


@pytest.mark.skipif(
    os.environ.get("LOAMZ_TEST_FUNCTIONS") != "1",
    reason="set LOAMZ_TEST_FUNCTIONS=1 with a runner that enforces memory and process limits",
)
def test_sql_function_runs_a_statement_with_a_typed_argument(base_url: str, ana_token: str) -> None:
    with Client(base_url, token=ana_token) as client:
        workspace = client.workspace("Main")
        schema = workspace.securable_id("nyc.main")
        url = f"/api/v1/workspaces/{workspace.id}"
        made = client._send("POST", f"{url}/securables", json={
            "kind": "function",
            "parent_id": schema,
            "name": f"echo_{uuid.uuid4().hex[:8]}",
            "definition": {
                "language": "sql",
                "description": "Echo a string",
                "body": "WITH arg AS (SELECT :text AS sample) SELECT sample FROM arg",
                "parameters": [
                    {"name": "text", "type": "string", "required": True, "description": ""},
                ],
                "reads": [],
            },
        })
        assert isinstance(made, dict)
        value = "North's \\ route"
        called = client._send("POST", f"{url}/functions/{made['id']}/call", json={
            "arguments": {"text": value},
            "wait_s": 60,
        })
        assert isinstance(called, dict)
        assert called["state"] == "succeeded", called["error"]
        result = called["result"]
        assert isinstance(result, dict)
        assert result["rows"] == [[value]]
