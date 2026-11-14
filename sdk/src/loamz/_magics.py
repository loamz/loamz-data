"""The parts of the notebook magics that need no IPython: reading the arguments, and running the statement. `loamz.notebook` wires them in."""

from __future__ import annotations

import shlex
from dataclasses import dataclass

from loamz.session import Session
from loamz.sql import Rows


@dataclass
class SqlCall:
    statement: str
    compute: str | None = None
    limit: int = 1000
    into: str | None = None


def parse_sql(line: str, cell: str | None) -> SqlCall:
    """Read ``%sql [options] statement`` or ``%%sql [options]`` followed by the statement in the cell.

    Options: ``-c NAME`` or ``--compute NAME`` (this statement's compute), ``--limit N`` (rows, at most 10000), ``--into NAME``
    (also keep the result in a variable of that name).
    """
    words = shlex.split(line, posix=True) if cell is not None else _split_options(line)
    call = SqlCall(statement="")
    rest: list[str] = []
    i = 0
    while i < len(words):
        word = words[i]
        if word in ("-c", "--compute") and i + 1 < len(words):
            call.compute = words[i + 1]
            i += 2
        elif word == "--limit" and i + 1 < len(words):
            call.limit = int(words[i + 1])
            i += 2
        elif word == "--into" and i + 1 < len(words):
            call.into = words[i + 1]
            i += 2
        else:
            rest.append(word)
            i += 1
    if cell is not None:
        if rest:
            raise ValueError(f"unknown option {rest[0]!r}; put the statement in the cell")
        call.statement = cell.strip()
    else:
        call.statement = " ".join(rest).strip()
    if not call.statement:
        raise ValueError("give a SQL statement")
    return call


def _split_options(line: str) -> list[str]:
    """Split a one-line magic: leading options become words, and everything from the first non-option is the statement."""
    words: list[str] = []
    text = line.strip()
    while text.startswith("-"):
        head, _, text = text.partition(" ")
        words.append(head)
        value, _, text = text.lstrip().partition(" ")
        words.append(value)
        text = text.lstrip()
    if text:
        words.append(text)
    return words


def run_sql(session: Session, call: SqlCall) -> Rows:
    return session.sql(call.statement, limit=call.limit, compute=call.compute)


def describe_computes(session: Session, now_ms: int) -> str:
    """A short list of the compute, marking the attached one."""
    attached = session.compute
    lines = []
    for c in session.computes():
        mark = "*" if attached in (c.name, c.id) else " "
        lines.append(f"{mark} {c.name}  {c.kind}  {c.state(now_ms)}")
    header = f"attached: {attached}" if attached else "attached: none (the server chooses)"
    return "\n".join([header, *lines])
