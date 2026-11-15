"""A stand-in for the Loamz Data API, as an httpx transport: the tests run with no network and no server."""

from __future__ import annotations

import json
from dataclasses import dataclass, field

import httpx

from loamz._json import JsonObject

WS = "11111111-1111-1111-1111-111111111111"
NYC = "aaaaaaaa-0000-0000-0000-000000000001"
MAIN = "aaaaaaaa-0000-0000-0000-000000000002"
TRIPS = "aaaaaaaa-0000-0000-0000-000000000003"
CODE = "aaaaaaaa-0000-0000-0000-000000000004"
OUT = "aaaaaaaa-0000-0000-0000-000000000005"
MACHINE = "cccccccc-0000-0000-0000-000000000001"
WAREHOUSE = "cccccccc-0000-0000-0000-000000000002"


@dataclass
class Call:
    method: str
    path: str
    query: dict[str, str]
    body: JsonObject
    auth: str


@dataclass
class FakeServer:
    """Answers the routes the SDK calls and remembers each request. `run_states` is what successive reads of a run say."""

    run_states: list[str] = field(default_factory=lambda: ["succeeded"])
    run_stderr: str = ""
    run_error: str = ""
    stats_status: int = 200
    calls: list[Call] = field(default_factory=list)
    _reads: int = 0

    @property
    def transport(self) -> httpx.MockTransport:
        return httpx.MockTransport(self._handle)

    def bodies(self, method: str, suffix: str) -> list[JsonObject]:
        return [c.body for c in self.calls if c.method == method and c.path.endswith(suffix)]

    def last(self, method: str, suffix: str) -> Call:
        return [c for c in self.calls if c.method == method and c.path.endswith(suffix)][-1]

    def _run(self, state: str) -> JsonObject:
        done = state in ("succeeded", "failed", "cancelled", "timed_out")
        return {
            "id": "rrrrrrrr-0000-0000-0000-000000000001",
            "kind": "job",
            "state": state,
            "title": "daily.py",
            "stdout": "hello\n" if done else "",
            "stderr": self.run_stderr if done else "",
            "error": self.run_error if state in ("failed", "timed_out") else "",
            "run_ms": 1200 if done else -1,
            "result": {"columns": [{"name": "n", "type": "BIGINT"}], "rows": [[3]], "truncated": False} if state == "succeeded" else None,
        }

    def _handle(self, request: httpx.Request) -> httpx.Response:
        body: JsonObject = json.loads(request.content) if request.content else {}
        query = dict(request.url.params)
        self.calls.append(Call(request.method, request.url.path, query, body, request.headers.get("authorization", "")))
        path, method = request.url.path, request.method
        base = f"/api/v1/workspaces/{WS}"

        if path == "/api/v1/me":
            return httpx.Response(
                200,
                json={
                    "subject": "ana-sub",
                    "email": "ana@acme.test",
                    "name": "Ana Test",
                    "kind": "person",
                    "workspaces": [
                        {"id": "99999999-9999-9999-9999-999999999999", "name": "Personal", "org_id": "p", "org_alias": "Personal", "admin": True},
                        {"id": WS, "name": "Main", "org_id": "acme", "org_alias": "acme", "admin": True},
                    ],
                },
            )
        if path == f"{base}/securables" and method == "GET":
            parent = query.get("parent_id", "")
            kids: dict[str, list[JsonObject]] = {
                "": [{"id": NYC, "name": "nyc", "kind": "catalog", "parent_id": ""}],
                NYC: [{"id": MAIN, "name": "main", "kind": "schema", "parent_id": NYC}],
                MAIN: [
                    {"id": TRIPS, "name": "trips", "kind": "table", "parent_id": MAIN},
                    {"id": CODE, "name": "code", "kind": "volume", "parent_id": MAIN},
                    {"id": OUT, "name": "results", "kind": "volume", "parent_id": MAIN},
                ],
            }
            return httpx.Response(200, json={"items": kids.get(parent, [])})
        if path == f"{base}/securables/{TRIPS}":
            return httpx.Response(200, json={"id": TRIPS, "name": "trips", "kind": "table", "owner": "ana-sub", "classification": "normal"})
        if path == f"{base}/tables/{TRIPS}":
            return httpx.Response(
                200,
                json={
                    "location": "s3://bucket/trips",
                    "columns": [
                        {"id": 1, "name": "trip_id", "type": "long", "required": True},
                        {"id": 2, "name": "fare", "type": "double", "required": False},
                    ],
                    "snapshots": [{"id": "1"}, {"id": "2"}],
                    "stats": {"records": 300, "data_files": 1, "size_bytes": 5400, "at_ms": 1},
                },
            )
        if path == f"{base}/tables/{TRIPS}/stats":
            if self.stats_status != 200:
                return httpx.Response(self.stats_status, json={"title": "Forbidden", "status": self.stats_status, "detail": "no"})
            return httpx.Response(
                200,
                json={
                    "records": 300,
                    "data_files": 1,
                    "columns": [
                        {"id": 1, "name": "trip_id", "values": 300, "nulls": 0, "min": "0", "max": "299"},
                        {"id": 2, "name": "fare", "values": 300, "nulls": 2, "min": "5", "max": "33.6"},
                    ],
                },
            )
        if path.startswith(f"{base}/git-credentials/") and path.endswith("/secret"):
            if "github.com" in path:
                return httpx.Response(200, json={"username": "ana-dev", "token": "ghp_test"})
            return httpx.Response(404, json={"title": "Not Found", "status": 404, "detail": "not found"})
        if path == f"{base}/run-secrets" and method == "GET":
            return httpx.Response(200, json={"items": [{"name": "pg_password", "created_ms": 1}]})
        if path == f"{base}/compute/targets":
            return httpx.Response(
                200,
                json={
                    "items": [
                        {"id": MACHINE, "name": "this-machine", "kind": "agent", "online": True, "max_memory_mb": 2048, "max_cpu_millis": 1000},
                        {"id": WAREHOUSE, "name": "nyc-warehouse", "kind": "serverless", "online": False, "max_memory_mb": 4096, "max_cpu_millis": 2000},
                    ]
                },
            )
        if path.startswith(f"{base}/compute/targets/") and path.endswith(("/start", "/stop")):
            return httpx.Response(204)
        if path == f"{base}/sql/statements":
            running = {**self._run("running"), "kind": "sql"}
            return httpx.Response(202 if len(self.run_states) > 1 else 200, json=running if len(self.run_states) > 1 else {**self._run(self.run_states[0]), "kind": "sql"})
        if path == f"{base}/runs" and method == "POST":
            return httpx.Response(202, json=self._run("queued"))
        if path == f"{base}/runs" and method == "GET":
            return httpx.Response(200, json={"items": [self._run("succeeded"), {**self._run("failed"), "id": "rrrrrrrr-0000-0000-0000-000000000002"}]})
        if path.startswith(f"{base}/runs/") and path.endswith("/cancel"):
            return httpx.Response(202, json=self._run("cancelled"))
        if path.startswith(f"{base}/runs/") and method == "GET":
            state = self.run_states[min(self._reads, len(self.run_states) - 1)]
            self._reads += 1
            return httpx.Response(200, json=self._run(state))
        if path == f"{base}/schedules" and method == "GET":
            return httpx.Response(200, json={"items": [{"id": "ssssssss-0000-0000-0000-000000000001", "name": "nightly", "state": "active", "cadence": "Every day at 02:00 UTC", "owner": "ana-sub", "next_run_ms": 5, "definition": {"kind": "sql"}}]})
        if path == f"{base}/schedules" and method == "POST":
            return httpx.Response(201, json={"id": "ssssssss-0000-0000-0000-000000000002", "name": body.get("name"), "state": "active"})
        if path.startswith(f"{base}/schedules/") and path.endswith("/run"):
            return httpx.Response(202, json=self._run("queued"))
        if path.startswith(f"{base}/schedules/"):
            return httpx.Response(204)
        return httpx.Response(404, json={"title": "Not Found", "status": 404, "detail": f"{method} {path}"})
