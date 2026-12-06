"""Runs SQL statements on Polars Nanook for one compute agent. Written by Loamz; `loamz-runner agent` starts it (server/runner/src/nanook)
with the agent's LOAMZ_NANOOK_* settings, one per organization and compute target:

  python -I nanook_sql.py DIR CLUSTER STATE

It starts (or reconnects to) one Nanook compute, says {"ready": true} on one line, then answers one line per statement:
{"spec", "storage", "limits"} in, a report {"state", "exit_code", "stdout", "stderr", "result", "error"} out. A statement sees only the
tables its run declared, each registered under its catalog.schema.table name as `pl.scan_iceberg(<its current metadata file>,
storage_options=<the lease's read-only credentials>)`, in an SQLContext that cannot read or write files (read_csv, read_parquet and the
like are refused: the server refused them first). A mistake in the SQL is an answer, not a crash. When stdin closes, it stops the compute
it started. Secrets are read from files and never printed.
"""

from __future__ import annotations

import dataclasses
import datetime
import decimal
import json
import logging
import math
import os
import pathlib
import sys
import time
from typing import TYPE_CHECKING, Literal, TextIO

import polars as pl
import polars_nanook as pn

if TYPE_CHECKING:
    from collections.abc import Callable

type Json = bool | int | float | str | list[Json] | dict[str, Json] | None
type Provider = Literal["ray", "kubernetes", "aws", "serverless"]

MAX_BYTES = 3_500_000
MAX_EXPORT = 1 << 30
SAFE_INT = 2**53
PROVIDERS: tuple[Provider, ...] = ("ray", "kubernetes", "aws", "serverless")


class Refused(Exception):
    """The request cannot be run; the message is for the person."""


@dataclasses.dataclass(frozen=True)
class Settings:
    """Where Nanook runs, from LOAMZ_NANOOK_*."""

    provider: Provider
    workspace: str
    client_id: str
    client_secret: str
    ray_address: str
    uri: str
    named: str
    workers: int
    cpus: float
    memory_gb: float
    idle_minutes: int
    region: str | None

    @staticmethod
    def from_env() -> Settings:
        env = os.environ.get
        provider = env("LOAMZ_NANOOK_PROVIDER", "")
        if provider not in PROVIDERS:
            raise Refused(f"LOAMZ_NANOOK_PROVIDER must be one of {', '.join(PROVIDERS)}")
        cloud = provider in ("aws", "serverless")

        def secret(name: str) -> str:
            path = env(name, "")
            if provider == "kubernetes" and not path:
                return ""
            try:
                return pathlib.Path(path).read_text().strip()
            except OSError:
                raise Refused(f"{name} does not name a readable file") from None

        return Settings(
            provider=provider,
            workspace=env("LOAMZ_NANOOK_WORKSPACE", ""),
            client_id=secret("LOAMZ_NANOOK_CLIENT_ID_FILE"),
            client_secret=secret("LOAMZ_NANOOK_CLIENT_SECRET_FILE"),
            ray_address=env("LOAMZ_NANOOK_RAY_ADDRESS", "auto"),
            uri=env("LOAMZ_NANOOK_URI", ""),
            named=env("LOAMZ_NANOOK_CLUSTER", ""),
            workers=int(env("LOAMZ_NANOOK_WORKERS", "1")),
            cpus=float(env("LOAMZ_NANOOK_CPUS", "2" if cloud else "1")),
            memory_gb=float(env("LOAMZ_NANOOK_MEMORY_GB", "4" if cloud else "2")),
            idle_minutes=int(env("LOAMZ_NANOOK_IDLE_MINUTES", "10")),
            region=env("LOAMZ_NANOOK_REGION") or None,
        )


class Compute:
    """One Nanook compute context, kept warm between statements."""

    def __init__(self, settings: Settings, cluster: str, state: pathlib.Path) -> None:
        self.settings = settings
        self.cluster = settings.named or cluster
        self.state = state
        self.ctx: pn.ClientContext = self._open()
        self.started = time.monotonic()

    def describe(self) -> str:
        return f"Polars Nanook ({self.settings.provider}, {self.cluster})"

    def _workspace_id(self) -> str:
        found = pn.Workspace.list(name=self.settings.workspace)
        if len(found) != 1:
            raise Refused(f"the Nanook workspace {self.settings.workspace!r} was not found")
        return str(found[0].id)

    def _open(self) -> pn.ClientContext:
        s = self.settings
        if s.provider == "kubernetes":
            # An engine someone runs on Kubernetes: addressed by its scheduler, never started or stopped here.
            return pn.ClusterContext(uri=s.uri)
        pn.authenticate(client_id=s.client_id, client_secret=s.client_secret, interactive=False)
        if s.provider == "ray":
            import ray
            from polars_nanook_ray import Ports, RayComputeContext, ServiceAccount

            if not ray.is_initialized():
                ray.init(address=s.ray_address, log_to_driver=False, logging_level=logging.WARNING)
            ctx = RayComputeContext(
                license=ServiceAccount(workspace_id=self._workspace_id(), client_id=s.client_id, client_secret=s.client_secret),
                accept_eula=False,
                name=self.cluster,
                workers=s.workers,
                cpus=s.cpus,
                memory=s.memory_gb,
                # Free ports on each node, and no dashboard: nothing fixed to clash with.
                ports=Ports(client=None, dashboard=None),
                observatory=False,
                # The engine never reads or writes a node's own disk for a query: only object storage.
                scheduler_overrides={"scheduler": {"allow_local_scans": False, "allow_local_sinks": False}},
            )
            # Reconnects when a cluster of this name already runs (an earlier helper's), so restarting this process keeps it warm.
            ctx.start()
            return ctx
        return self._open_cloud()

    def _open_cloud(self) -> pn.ComputeContext:
        s = self.settings
        known = self._remembered()
        if known is not None:
            try:
                ctx = pn.ComputeContext.connect(known, workspace=s.workspace)
                if ctx.get_status().is_available():
                    ctx.start(wait=True)
                    return ctx
            except (RuntimeError, ValueError, OSError):
                logging.warning("the compute this agent started before is gone; starting another")
        if s.named:
            ctx = pn.ComputeContext(workspace=s.workspace, name=s.named)
        else:
            ctx = pn.ComputeContext(
                workspace=s.workspace,
                provider=s.provider,  # type: ignore[arg-type]
                cpus=int(s.cpus),
                memory=int(s.memory_gb),
                cluster_size=s.workers,
                idle_timeout_mins=max(10, s.idle_minutes),
                region=s.region,
                labels=["loamz"],
            )
        ctx.start(wait=True)
        self._remember(ctx)
        return ctx

    def _remembered(self) -> str | None:
        try:
            value = json.loads(self.state.read_text()).get("compute_id")
        except (OSError, ValueError, AttributeError):
            return None
        return value if isinstance(value, str) else None

    def _remember(self, ctx: pn.ComputeContext) -> None:
        compute_id = getattr(ctx, "_compute_id", None)
        if compute_id is not None:
            self.state.write_text(json.dumps({"compute_id": str(compute_id)}))

    def context(self) -> pn.ClientContext:
        """The compute, started again when the provider stopped it for being idle."""
        if isinstance(self.ctx, pn.ComputeContext) and not self.ctx.get_status().is_available():
            self.ctx = self._open_cloud()
        return self.ctx

    def close(self) -> None:
        if self.settings.provider == "kubernetes":
            return
        try:
            self.ctx.stop()  # type: ignore[attr-defined]
        except (RuntimeError, ValueError, OSError) as e:
            logging.warning("the compute could not be stopped: %s", e)
        if self.settings.provider in ("aws", "serverless"):
            self.state.unlink(missing_ok=True)


def cell(v: object) -> Json:
    """One value as JSON: integers beyond what a browser holds exactly, and anything unusual, become text."""
    if v is None or isinstance(v, (bool, str)):
        return v
    if isinstance(v, int):
        return v if abs(v) < SAFE_INT else str(v)
    if isinstance(v, float):
        return v if math.isfinite(v) else str(v)
    if isinstance(v, (bytes, bytearray)):
        return v.hex()
    if isinstance(v, (datetime.datetime, datetime.date, datetime.time)):
        return v.isoformat()
    if isinstance(v, (list, tuple)):
        return [cell(x) for x in v]
    if isinstance(v, dict):
        return {str(k): cell(x) for k, x in v.items()}
    if isinstance(v, decimal.Decimal):
        return str(v)
    return str(v)


def text(obj: object, key: str) -> str:
    value = obj.get(key) if isinstance(obj, dict) else None
    if not isinstance(value, str) or not value:
        raise Refused("the work request is incomplete")
    return value


def storage_options(storage: dict[str, object]) -> dict[str, str]:
    """The lease's credentials, which read only the declared tables' folders. Iceberg's own names: PyIceberg reads the metadata with
    them, and Polars turns them into its reader's; `aws_allow_http` is the reader's own, for an endpoint without TLS (development)."""
    endpoint = text(storage, "endpoint")
    region = storage.get("region")
    return {
        "s3.endpoint": endpoint,
        "s3.access-key-id": text(storage, "key_id"),
        "s3.secret-access-key": text(storage, "secret"),
        "s3.session-token": text(storage, "session_token"),
        "s3.region": region if isinstance(region, str) and region else "us-east-1",
        "s3.force-virtual-addressing": "false",
        "aws_allow_http": "true" if endpoint.startswith("http://") else "false",
    }


def tables(spec: dict[str, object], storage: object) -> pl.SQLContext[pl.LazyFrame]:
    """An SQLContext with the declared tables and nothing else; it cannot read or write files."""
    ctx: pl.SQLContext[pl.LazyFrame] = pl.SQLContext(allow_file_reads=False, allow_file_writes=False)
    listed = spec.get("tables")
    if not isinstance(listed, list):
        raise Refused("the work request has no tables")
    if not listed:
        return ctx
    if not isinstance(storage, dict):
        raise Refused("the run has no storage")
    options = storage_options(storage)
    bucket = text(storage, "bucket")
    located = storage.get("tables")
    for table in listed:
        name = text(table, "name")
        parts = name.split(".")
        if len(parts) != 3 or not all(parts):
            raise Refused("invalid table name")
        entry = located.get(text(table, "id")) if isinstance(located, dict) else None
        uri = text(entry, "uri").rstrip("/")
        metadata = text(entry, "metadata")
        version = metadata.removeprefix("metadata/")
        if not uri.startswith(f"s3://{bucket}/") or version == metadata or "/" in version or not version.endswith(".metadata.json"):
            raise Refused("invalid table location")
        ctx.register(name, pl.scan_iceberg(f"{uri}/{metadata}", storage_options=options))
    return ctx


def preview(df: pl.DataFrame, limit: int) -> tuple[list[Json], bool]:
    out: list[Json] = []
    size = 0
    truncated = df.height > limit
    for row in df.head(limit).rows():
        values = [cell(v) for v in row]
        size += len(json.dumps(values))
        if size > MAX_BYTES:
            return out, True
        out.append(values)
    return out, truncated


def columns(df: pl.DataFrame) -> list[Json]:
    return [{"name": n, "type": str(t)} for n, t in df.schema.items()]


def export(df: pl.DataFrame, spec: dict[str, object], folder: pathlib.Path) -> dict[str, Json]:
    """The whole result as a file the agent stores beside the data: an Arrow IPC stream, or Parquet (with the first rows shown)."""
    parquet = spec.get("export_format") == "parquet"
    path = folder / ("result.parquet" if parquet else "result.arrow")
    if parquet:
        df.write_parquet(path, compression="snappy")
    else:
        # Plain strings, not views: what every Arrow reader (Flight SQL clients included) understands.
        df.write_ipc_stream(path, compat_level=pl.CompatLevel.oldest())
    size = path.stat().st_size
    if size > MAX_EXPORT:
        path.unlink(missing_ok=True)
        raise Refused("the result is larger than the limit")
    rows, truncated = preview(df, 20) if parquet else ([], False)
    return {
        "columns": columns(df),
        "rows": rows,
        "truncated": truncated,
        "export": {"rows": df.height, "bytes": size, "format": "parquet" if parquet else "arrow"},
    }


def report(state: str, result: dict[str, Json] | None, error: str = "", stdout: str = "") -> dict[str, Json]:
    return {
        "state": state,
        "exit_code": 0 if state == "succeeded" else -1,
        "stdout": stdout,
        "stderr": "",
        "result": json.dumps(result) if result is not None else "",
        "error": error,
    }


def short(e: BaseException) -> str:
    return " ".join(str(e).split())[:300] or type(e).__name__


class Server:
    def __init__(self, compute: Compute, folder: pathlib.Path) -> None:
        self.compute = compute
        self.folder = folder

    def run(self, request: object) -> tuple[dict[str, Json], bool]:
        """The report, and whether this process can take another statement (not after the compute itself failed)."""
        if not isinstance(request, dict) or not isinstance(spec := request.get("spec"), dict):
            return report("failed", None, "invalid work request"), True
        try:
            if spec.get("target_table"):
                raise Refused("writing a table from a statement is not supported on Nanook yet")
            sql = text(spec, "sql")
            limit = spec.get("limit", 1000)
            limit = min(max(limit, 0), 1_000_000) if isinstance(limit, int) else 1000
            began = time.monotonic()
            frame = tables(spec, request.get("storage")).execute(sql, eager=False)
        except Refused as e:
            return report("failed", None, str(e)), True
        # A mistake in the SQL is an answer.
        except Exception as e:  # noqa: BLE001
            return report("failed", None, f"the SQL statement could not be run: {short(e)}"), True
        planned = time.monotonic()
        try:
            ctx = self.compute.context()
            whole = spec.get("export") is True
            df = (frame if whole else frame.head(limit + 1)).remote(ctx).collect()
            if whole:
                answer = export(df, spec, self.folder)
            else:
                rows, truncated = preview(df, limit)
                answer = {"columns": columns(df), "rows": rows, "truncated": truncated}
        except Refused as e:
            return report("failed", None, str(e)), True
        except pl.exceptions.PolarsError as e:
            return report("failed", None, f"the SQL statement could not be run: {short(e)}"), True
        # The compute itself failed: answer, and stop so the next statement gets a fresh process.
        except Exception as e:
            logging.exception("the Nanook compute failed")
            return report("failed", None, f"the Nanook compute failed: {short(e)}"), False
        done = time.monotonic()
        answer["stats"] = {"prepare_ms": int((planned - began) * 1000), "run_ms": int((done - planned) * 1000)}
        return report("succeeded", answer, stdout=f"ran on {self.compute.describe()}"), True


def serve(read: Callable[[], str], write: Callable[[str], None], server: Server) -> None:
    while line := read():
        try:
            request: object = json.loads(line)
        except ValueError:
            request = None
        answer, healthy = server.run(request)
        write(json.dumps(answer) + "\n")
        if not healthy:
            return


def main() -> int:
    # The protocol has stdout to itself: anything else printing (Ray, the engine) goes to stderr, the agent's log of this helper.
    protocol: TextIO = os.fdopen(os.dup(1), "w", buffering=1)
    os.dup2(2, 1)
    sys.stdout = sys.stderr
    logging.basicConfig(level=logging.INFO, stream=sys.stderr, format="nanook_sql: %(levelname)s %(message)s")
    if len(sys.argv) != 4:
        protocol.write(json.dumps({"ready": False, "error": "usage: nanook_sql.py DIR CLUSTER STATE"}) + "\n")
        return 2
    folder, cluster, state = pathlib.Path(sys.argv[1]), sys.argv[2], pathlib.Path(sys.argv[3])

    def write(text: str) -> None:
        protocol.write(text)
        protocol.flush()

    try:
        compute = Compute(Settings.from_env(), cluster, state)
    # Said to the agent, which reports it on the run.
    except Exception as e:
        logging.exception("Nanook could not start")
        write(json.dumps({"ready": False, "error": short(e)}) + "\n")
        return 1
    write(json.dumps({"ready": True, "engine": compute.describe()}) + "\n")
    try:
        serve(sys.stdin.readline, write, Server(compute, folder))
    finally:
        compute.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
