from __future__ import annotations

import argparse
import json
import sys
import time
from collections.abc import Sequence

from loamz._json import JsonObject
from loamz.client import Client, RunHandle, WorkspaceHandle
from loamz.errors import LoamzError
from loamz.models import Compute, Run, Schedule


def _format_table(headers: list[str], rows: Sequence[Sequence[object]]) -> str:
    if not headers and not rows:
        return "(empty)"

    str_rows = [[str(val if val is not None else "") for val in row] for row in rows]
    widths = [len(h) for h in headers]
    for row in str_rows:
        for i, val in enumerate(row):
            if i < len(widths):
                widths[i] = max(widths[i], len(val))
            else:
                widths.append(len(val))

    header_line = "  ".join(h.ljust(widths[i]) for i, h in enumerate(headers))
    sep_line = "  ".join("-" * widths[i] for i in range(len(headers)))
    data_lines = ["  ".join(val.ljust(widths[i]) for i, val in enumerate(row)) for row in str_rows]
    return "\n".join([header_line, sep_line, *data_lines])


def _print_json(value: object) -> None:
    print(json.dumps(value, indent=2))


def _compute_row(c: Compute, now_ms: int) -> list[str]:
    gb = c.max_memory_mb / 1024
    size = f"{c.max_cpu_millis / 1000:g} CPU · {gb:g} GB"
    return [c.name, c.kind, c.state(now_ms), size, c.id]


def _run_row(r: Run) -> list[str]:
    took = f"{r.run_ms / 1000:.1f} s" if r.run_ms >= 0 else ""
    return [r.id, r.state, r.kind, r.title[:60], took]


def _run_json(r: Run) -> JsonObject:
    return {
        "id": r.id,
        "kind": r.kind,
        "state": r.state,
        "title": r.title,
        "error": r.error,
        "run_ms": r.run_ms,
        "launched": r.launched,
        "schedule_id": r.schedule_id,
    }


def _schedule_row(s: Schedule) -> list[str]:
    return [s.id, s.name, s.state, s.cadence, s.owner]


def _print_logs(run: Run) -> None:
    if run.stdout:
        sys.stdout.write(run.stdout if run.stdout.endswith("\n") else run.stdout + "\n")
    if run.stderr:
        sys.stderr.write(run.stderr if run.stderr.endswith("\n") else run.stderr + "\n")


def _follow(handle: RunHandle, timeout: float) -> int:
    """Wait for a run, print what it printed, and say how it ended: 0 if it succeeded."""
    run = handle.wait(timeout=timeout)
    _print_logs(run)
    if run.state != "succeeded":
        print(f"Run {run.id} {run.state}" + (f": {run.error}" if run.error else ""), file=sys.stderr)
        return 1
    return 0


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="loamz",
        description="Loamz Data CLI: inspect catalogs, run queries and jobs, manage compute and schedules, check identity.",
    )
    parser.add_argument("--url", default=None, help="Base URL of Loamz Data API (default: LOAMZ_URL or http://127.0.0.1:8020)")
    parser.add_argument("--token", default=None, help="Bearer token (default: LOAMZ_TOKEN, or the file LOAMZ_TOKEN_FILE)")
    parser.add_argument("--workspace", "-w", default=None, help="Workspace name or ID (default: LOAMZ_WORKSPACE, else the first one)")

    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--workspace", "-w", default=argparse.SUPPRESS, help="Workspace name or ID")

    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("whoami", parents=[common], help="Show current user identity and workspaces")
    p.add_argument("--json", action="store_true", help="Output as JSON")

    p = sub.add_parser("ls", parents=[common], help="List catalogs, schemas, or tables")
    p.add_argument("target", nargs="?", default=None, help="Optional catalog or catalog.schema to inspect")
    p.add_argument("--json", action="store_true", help="Output as JSON")

    p = sub.add_parser("describe", parents=[common], help="Show a table's columns, owner and size (reads no data)")
    p.add_argument("table", help="catalog.schema.table")
    p.add_argument("--json", action="store_true", help="Output as JSON")

    p = sub.add_parser("sql", parents=[common], help="Run a SQL statement on a compute")
    p.add_argument("statement", help="SQL statement to execute")
    p.add_argument("--limit", type=int, default=1000, help="Row limit (default: 1000)")
    p.add_argument("--compute", "-c", default=None, help="Compute name or id (default: LOAMZ_COMPUTE, else the server chooses)")
    p.add_argument("--json", action="store_true", help="Output as JSON")

    p = sub.add_parser("compute", parents=[common], help="List, start or stop compute")
    csub = p.add_subparsers(dest="compute_command", required=True)
    cp = csub.add_parser("ls", parents=[common], help="List the workspace's compute")
    cp.add_argument("--json", action="store_true", help="Output as JSON")
    cp = csub.add_parser("start", parents=[common], help="Start serverless compute now (workspace admins)")
    cp.add_argument("name", help="Compute name or id")
    cp = csub.add_parser("stop", parents=[common], help="Stop serverless compute now (workspace admins)")
    cp.add_argument("name", help="Compute name or id")

    p = sub.add_parser("run", parents=[common], help="Run a Python file as a job on a compute")
    p.add_argument("file", help="A file on this machine, or one in a volume as catalog.schema.volume:path/to/file.py")
    p.add_argument("--compute", "-c", default=None, help="Compute name or id (default: LOAMZ_COMPUTE, else the server chooses)")
    p.add_argument("--python-path", action="append", default=[], metavar="VOLUME:FOLDER", help="A folder the code may import from, such as workspace.files.shared:common (repeat for more)")
    p.add_argument("--input", action="append", default=[], metavar="NAME", help="A table or volume the code may read (repeat)")
    p.add_argument("--read", action="append", default=[], metavar="VOLUME", help="A volume the code reads in place (repeat)")
    p.add_argument("--output", default=None, metavar="VOLUME", help="The volume the code's /workspace is saved to")
    p.add_argument("--write-table", action="append", default=[], metavar="TABLE", help="A table the code may write (repeat)")
    p.add_argument("--secret", action="append", default=[], metavar="NAME", help="A workspace secret handed to the code as loamz.secret(NAME) (repeat)")
    p.add_argument("--title", default=None, help="A name for the run")
    p.add_argument("--timeout", type=int, default=None, help="Seconds the run may take")
    p.add_argument("--follow", "-f", action="store_true", help="Wait for it to end and print its output (exit 1 if it fails)")
    p.add_argument("--json", action="store_true", help="Output as JSON")

    p = sub.add_parser("runs", parents=[common], help="List recent runs")
    p.add_argument("--state", default=None, help="Only runs in this state (queued, running, succeeded, failed, cancelled, timed_out)")
    p.add_argument("--kind", choices=["sql", "job"], default=None, help="Only statements or only jobs")
    p.add_argument("--limit", type=int, default=20, help="How many (default: 20)")
    p.add_argument("--json", action="store_true", help="Output as JSON")

    p = sub.add_parser("logs", parents=[common], help="Show what a run printed")
    p.add_argument("run_id", help="The run's id")
    p.add_argument("--follow", "-f", action="store_true", help="Wait for the run to end first")

    p = sub.add_parser("cancel", parents=[common], help="Stop a run")
    p.add_argument("run_id", help="The run's id")

    p = sub.add_parser("schedule", parents=[common], help="List, create, pause, resume, fire or delete schedules")
    ssub = p.add_subparsers(dest="schedule_command", required=True)
    sp = ssub.add_parser("ls", parents=[common], help="List schedules")
    sp.add_argument("--json", action="store_true", help="Output as JSON")
    sp = ssub.add_parser("create", parents=[common], help="Schedule a SQL statement or a Python file")
    sp.add_argument("name", help="A name for the schedule")
    sp.add_argument("--cron", default=None, help="A UTC cron expression, such as '0 2 * * *'")
    sp.add_argument("--every", type=int, default=None, metavar="SECONDS", help="Or every this many seconds (60 or more)")
    sp.add_argument("--sql", default=None, help="The SQL statement to run")
    sp.add_argument("--file", default=None, help="A file on this machine, or catalog.schema.volume:path/to/file.py")
    sp.add_argument("--compute", "-c", default=None, help="Compute for a file job (default: LOAMZ_COMPUTE)")
    sp.add_argument("--python-path", action="append", default=[], metavar="VOLUME:FOLDER", help="A folder the code may import from, such as workspace.files.shared:common (repeat)")
    sp.add_argument("--output", default=None, metavar="VOLUME", help="The volume the code's /workspace is saved to")
    for verb in ("pause", "resume", "run", "rm"):
        sp = ssub.add_parser(verb, parents=[common], help={"rm": "Delete a schedule"}.get(verb, f"{verb.capitalize()} a schedule"))
        sp.add_argument("schedule_id", help="The schedule's id")

    p = sub.add_parser("secrets", parents=[common], help="List the workspace's secrets for jobs (names only; admins save them in the console)")
    p.add_argument("--json", action="store_true", help="Output as JSON")

    p = sub.add_parser("import", parents=[common], help="Bring a CSV or Parquet file in as a table")
    p.add_argument("file", help="A .csv or .parquet file on this machine")
    p.add_argument("table", help="Where it goes, as catalog.schema.table")
    p.add_argument("--append", action="store_true", help="Add the rows to a table that exists")

    p = sub.add_parser("import-volume", parents=[common], help="Bring a file that is already in a volume in as a table (run on the workspace's compute)")
    p.add_argument("volume", help="The volume, as catalog.schema.volume (or its id)")
    p.add_argument("path", help="The file's path inside the volume")
    p.add_argument("table", help="Where it goes, as catalog.schema.table")
    p.add_argument("--append", action="store_true", help="Add the rows to a table that exists")
    return parser


def _ls(ws: WorkspaceHandle, target: str | None, as_json: bool) -> int:
    if not target:
        found = ws.catalogs()
        if as_json:
            _print_json([{"id": c.id, "name": c.name, "kind": c.kind} for c in found])
        else:
            print(_format_table(["Catalog", "ID", "Owner"], [[c.name, c.id, c.owner] for c in found]))
        return 0
    parts = target.split(".")
    if len(parts) == 1:
        schemas = ws.schemas(parts[0])
        if as_json:
            _print_json([{"id": s.id, "name": s.name, "kind": s.kind} for s in schemas])
        else:
            print(_format_table(["Schema", "ID", "Owner"], [[s.name, s.id, s.owner] for s in schemas]))
        return 0
    tables = ws.tables(parts[0], parts[1])
    if as_json:
        _print_json([{"id": t.id, "name": t.name, "kind": t.kind} for t in tables])
    else:
        print(_format_table(["Table", "ID", "Owner"], [[t.name, t.id, t.owner] for t in tables]))
    return 0


def _command(args: argparse.Namespace, client: Client) -> int:
    if args.command == "whoami":
        me = client.me()
        if args.json:
            _print_json(
                {
                    "subject": me.subject,
                    "email": me.email,
                    "name": me.name,
                    "kind": me.kind,
                    "workspaces": [
                        {"id": w.id, "name": w.name, "org_alias": w.org_alias, "org_id": w.org_id, "admin": w.admin}
                        for w in me.workspaces
                    ],
                }
            )
        else:
            print(f"Logged in as: {me.name} <{me.email}> ({me.subject})")
            if me.workspaces:
                print("\nWorkspaces:")
                rows = [[w.id, w.name, w.org_alias or w.org_id, str(w.admin)] for w in me.workspaces]
                print(_format_table(["ID", "Name", "Organization", "Admin"], rows))
        return 0

    ws = client.workspace(getattr(args, "workspace", None))
    now_ms = int(time.time() * 1000)

    if args.command == "ls":
        return _ls(ws, args.target, args.json)

    if args.command == "describe":
        if len(args.table.split(".")) != 3:
            print("Error: name the table as catalog.schema.table.", file=sys.stderr)
            return 1
        d = ws.describe(args.table)
        if args.json:
            _print_json(
                {
                    "name": d.name,
                    "id": d.id,
                    "owner": d.owner,
                    "classification": d.classification,
                    "records": d.records,
                    "data_files": d.data_files,
                    "size_bytes": d.size_bytes,
                    "location": d.location,
                    "snapshots": d.snapshots,
                    "columns": [
                        {"id": c.id, "name": c.name, "type": c.type, "required": c.required, "values": c.values, "nulls": c.nulls, "min": c.min, "max": c.max}
                        for c in d.columns
                    ],
                }
            )
        else:
            print(f"{d.name}   owner {d.owner}   {d.records if d.records is not None else '?'} rows   {d.data_files if d.data_files is not None else '?'} files")
            rows = [[c.name, c.type, "yes" if c.required else "", c.values, c.nulls, c.min, c.max] for c in d.columns]
            print(_format_table(["Column", "Type", "Required", "Values", "Empty", "Smallest", "Largest"], rows))
        return 0

    if args.command == "sql":
        result = ws.sql(args.statement, limit=args.limit, compute=args.compute)
        if args.json:
            _print_json([dict(zip(result.columns, row, strict=False)) for row in result.rows])
        else:
            print(_format_table(result.columns, result.rows))
            print(f"\n({len(result.rows)} rows)")
        return 0

    if args.command == "compute":
        if args.compute_command == "ls":
            found = ws.computes()
            if args.json:
                _print_json([{"id": c.id, "name": c.name, "kind": c.kind, "state": c.state(now_ms)} for c in found])
            else:
                print(_format_table(["Name", "Kind", "State", "Size", "ID"], [_compute_row(c, now_ms) for c in found]))
        elif args.compute_command == "start":
            ws.start_compute(args.name)
            print(f"starting {args.name}")
        else:
            ws.stop_compute(args.name)
            print(f"stopped {args.name}")
        return 0

    if args.command == "secrets":
        names = ws.secret_names()
        if args.json:
            _print_json(names)
        else:
            print("\n".join(names) if names else "no secrets saved")
        return 0

    if args.command == "run":
        handle = ws.run(
            args.file,
            compute=args.compute,
            python_path=args.python_path,
            inputs=args.input,
            reads=args.read,
            output=args.output,
            table_writes=args.write_table,
            secrets=args.secret,
            title=args.title,
            timeout_s=args.timeout,
        )
        if args.json and not args.follow:
            _print_json(_run_json(handle.run))
        elif not args.follow:
            print(f"run {handle.id} {handle.state}")
        if args.follow:
            code = _follow(handle, timeout=float(args.timeout or 900) + 60.0)
            if args.json:
                _print_json(_run_json(handle.run))
            return code
        return 0

    if args.command == "runs":
        found = ws.runs(kind=args.kind, state=args.state, limit=args.limit)
        if args.json:
            _print_json([_run_json(r) for r in found])
        else:
            print(_format_table(["ID", "State", "Kind", "What", "Took"], [_run_row(r) for r in found]))
        return 0

    if args.command == "logs":
        run = ws.get_run(args.run_id)
        if args.follow:
            run = RunHandle(ws, run).wait()
        _print_logs(run)
        return 0

    if args.command == "cancel":
        run = ws.cancel(args.run_id)
        print(f"run {run.id} {run.state}")
        return 0

    if args.command == "schedule":
        verb = args.schedule_command
        if verb == "ls":
            found = ws.schedules()
            if args.json:
                _print_json([{"id": s.id, "name": s.name, "state": s.state, "cadence": s.cadence} for s in found])
            else:
                print(_format_table(["ID", "Name", "State", "Cadence", "Owner"], [_schedule_row(s) for s in found]))
        elif verb == "create":
            made = ws.schedule(
                args.name,
                cron=args.cron,
                every=args.every,
                sql=args.sql,
                file=args.file,
                compute=args.compute,
                python_path=args.python_path,
                output=args.output,
            )
            print(f"schedule {made.id} {made.name} {made.state}")
        elif verb == "pause":
            ws.pause_schedule(args.schedule_id)
            print("paused")
        elif verb == "resume":
            ws.resume_schedule(args.schedule_id)
            print("resumed")
        elif verb == "run":
            fired = ws.run_schedule(args.schedule_id)
            print(f"run {fired.id} {fired.state}")
        else:
            ws.delete_schedule(args.schedule_id)
            print("deleted")
        return 0

    if args.command == "import-volume":
        run = ws.import_from_volume(args.table, args.volume, args.path, mode="append" if args.append else "create")
        print(run.stdout.strip() or f"imported into {args.table}")
        return 0

    if args.command == "import":
        if len(args.table.split(".")) != 3:
            print("Error: name the table as catalog.schema.table.", file=sys.stderr)
            return 1
        rows_in = ws.table(args.table).import_file(args.file, append=args.append)
        print(f"{rows_in} rows from {args.file} are in {args.table}")
        return 0

    return 0


def main(argv: list[str] | None = None) -> int:
    args = _build_parser().parse_args(argv)
    try:
        client = Client(base_url=args.url, token=args.token)
        return _command(args, client)
    except LoamzError as e:
        print(f"Error ({e.status}): {e.detail or e.title}", file=sys.stderr)
        return 1
    except (ValueError, FileNotFoundError) as e:
        print(f"Error: {e}", file=sys.stderr)
        return 1
    except Exception as e:  # noqa: BLE001 - the CLI answers with a message, never a traceback
        print(f"Error: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
