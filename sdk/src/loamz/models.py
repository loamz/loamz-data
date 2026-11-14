from __future__ import annotations

from dataclasses import dataclass, field

from loamz._json import JsonObject, flag, integer, items, obj, text

# The states a run ends in: after one of these nothing changes.
TERMINAL_STATES = frozenset({"succeeded", "failed", "cancelled", "timed_out"})

# How long a serverless warehouse stays up after its last statement (what the endpoint is deployed with).
IDLE_STOP_MS = 60_000


@dataclass
class Workspace:
    id: str
    name: str
    org_id: str
    org_alias: str
    admin: bool = False

    @classmethod
    def from_dict(cls, data: JsonObject) -> Workspace:
        return cls(
            id=text(data, "id"),
            name=text(data, "name"),
            org_id=text(data, "org_id"),
            org_alias=text(data, "org_alias"),
            admin=flag(data, "admin"),
        )


@dataclass
class Me:
    subject: str
    email: str
    name: str
    kind: str
    workspaces: list[Workspace] = field(default_factory=list)
    orgs: list[JsonObject] = field(default_factory=list)
    groups: list[str] = field(default_factory=list)
    platform_admin: bool = False

    @classmethod
    def from_dict(cls, data: JsonObject) -> Me:
        groups = data.get("groups")
        return cls(
            subject=text(data, "subject"),
            email=text(data, "email"),
            name=text(data, "name"),
            kind=text(data, "kind", "person"),
            workspaces=[Workspace.from_dict(w) for w in items(data, "workspaces")],
            orgs=items(data, "orgs"),
            groups=[g for g in groups if isinstance(g, str)] if isinstance(groups, list) else [],
            platform_admin=flag(data, "platform_admin"),
        )


@dataclass
class Securable:
    id: str
    name: str
    kind: str
    parent_id: str
    owner: str = ""
    classification: str = "normal"
    consistency: str = "transaction"
    placement: str = "local"
    created_ms: int = 0

    @classmethod
    def from_dict(cls, data: JsonObject) -> Securable:
        return cls(
            id=text(data, "id"),
            name=text(data, "name"),
            kind=text(data, "kind"),
            parent_id=text(data, "parent_id"),
            owner=text(data, "owner"),
            classification=text(data, "classification", "normal"),
            consistency=text(data, "consistency", "transaction"),
            placement=text(data, "placement", "local"),
            created_ms=integer(data, "created_ms"),
        )


@dataclass
class Compute:
    """A piece of compute attached to a workspace: a machine that connects out, or a serverless SQL warehouse."""

    id: str
    name: str
    kind: str  # "agent" (a machine) or "serverless"
    online: bool = False
    max_memory_mb: int = 0
    max_cpu_millis: int = 0
    last_seen_ms: int = 0
    last_used_ms: int = 0
    starting: bool = False
    stopped_ms: int = 0
    created_ms: int = 0

    @classmethod
    def from_dict(cls, data: JsonObject) -> Compute:
        return cls(
            id=text(data, "id"),
            name=text(data, "name"),
            kind=text(data, "kind", "agent"),
            online=flag(data, "online"),
            max_memory_mb=integer(data, "max_memory_mb"),
            max_cpu_millis=integer(data, "max_cpu_millis"),
            last_seen_ms=integer(data, "last_seen_ms"),
            last_used_ms=integer(data, "last_used_ms"),
            starting=flag(data, "starting"),
            stopped_ms=integer(data, "stopped_ms"),
            created_ms=integer(data, "created_ms"),
        )

    def state(self, now_ms: int) -> str:
        """`running`, `starting`, `stopped` or `offline`, as the console shows it."""
        if self.kind == "serverless":
            if self.starting:
                return "starting"
            warm = self.last_used_ms > 0 and self.stopped_ms < self.last_used_ms and now_ms - self.last_used_ms < IDLE_STOP_MS
            return "running" if warm else "stopped"
        return "running" if self.online else "offline"


def _list(value: object) -> list[object]:
    return list(value) if isinstance(value, list) else []


@dataclass
class Run:
    """A statement or a job as the server reports it."""

    id: str
    kind: str  # "sql" or "job"
    state: str
    title: str = ""
    requested_by: str = ""
    target_id: str = ""
    created_ms: int = 0
    started_ms: int = 0
    finished_ms: int = 0
    error: str = ""
    exit_code: int = 0
    stdout: str = ""
    stderr: str = ""
    queued_ms: int = -1
    run_ms: int = -1
    launched: str = ""
    schedule_id: str = ""
    columns: list[str] = field(default_factory=list)
    rows: list[list[object]] = field(default_factory=list)

    @property
    def done(self) -> bool:
        return self.state in TERMINAL_STATES

    @classmethod
    def from_dict(cls, data: JsonObject) -> Run:
        result = obj(data.get("result"))
        return cls(
            id=text(data, "id"),
            kind=text(data, "kind"),
            state=text(data, "state", "queued"),
            title=text(data, "title"),
            requested_by=text(data, "requested_by"),
            target_id=text(data, "target_id"),
            created_ms=integer(data, "created_ms"),
            started_ms=integer(data, "started_ms"),
            finished_ms=integer(data, "finished_ms"),
            error=text(data, "error"),
            exit_code=integer(data, "exit_code"),
            stdout=text(data, "stdout"),
            stderr=text(data, "stderr"),
            queued_ms=integer(data, "queued_ms", -1),
            run_ms=integer(data, "run_ms", -1),
            launched=text(data, "launched"),
            schedule_id=text(data, "schedule_id"),
            columns=[text(c, "name") if isinstance(c, dict) else str(c) for c in _list(result.get("columns"))],
            rows=[list(r) for r in _list(result.get("rows")) if isinstance(r, list)],
        )


@dataclass
class Schedule:
    id: str
    name: str
    state: str
    cadence: str = ""
    cadence_kind: str = ""
    next_run_ms: int = 0
    owner: str = ""
    last_error: str = ""
    created_ms: int = 0
    definition: JsonObject = field(default_factory=dict)

    @classmethod
    def from_dict(cls, data: JsonObject) -> Schedule:
        return cls(
            id=text(data, "id"),
            name=text(data, "name"),
            state=text(data, "state"),
            cadence=text(data, "cadence"),
            cadence_kind=text(data, "cadence_kind"),
            next_run_ms=integer(data, "next_run_ms"),
            owner=text(data, "owner"),
            last_error=text(data, "last_error"),
            created_ms=integer(data, "created_ms"),
            definition=obj(data.get("definition")),
        )


@dataclass
class Column:
    id: int
    name: str
    type: str
    required: bool = False
    values: int | None = None
    nulls: int | None = None
    min: str | None = None
    max: str | None = None


@dataclass
class TableDescription:
    """What a table is: its columns (with what its files recorded about each), where it is, who owns it, how big."""

    name: str
    id: str
    owner: str
    columns: list[Column]
    records: int | None = None
    data_files: int | None = None
    size_bytes: int | None = None
    location: str = ""
    snapshots: int = 0
    classification: str = "normal"

    def __str__(self) -> str:
        rows = "?" if self.records is None else str(self.records)
        lines = [f"{self.name}  (owner {self.owner}, {rows} rows)"]
        lines += [f"  {c.name}  {c.type}{'' if c.required else '  null'}" for c in self.columns]
        return "\n".join(lines)
