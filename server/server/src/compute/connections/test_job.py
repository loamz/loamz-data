# Tests an external connection through the runner's egress door.
# The sandbox has no network and never receives the password: the runner's egress proxy handles
# authentication and forwards only to the declared host and port.
import json
import os
import socket
import struct
import sys
import time

sys.path.insert(0, "/inputs/job")
import loamz_doors  # noqa: E402

SPEC = json.loads(bytes.fromhex("__SPEC__").decode())
conn_name = SPEC["connection"]
kind = SPEC["kind"]
database = SPEC.get("database") or "postgres"
username = SPEC.get("username") or "loamz"

host, port = loamz_doors.egress(conn_name)


def _pg_startup(sock, user, db):
    params = f"user\0{user}\0database\0{db}\0\0".encode()
    msg = struct.pack("!II", 8 + len(params), 196608) + params
    sock.sendall(msg)
    while True:
        hdr = _recv_exact(sock, 5)
        tag = chr(hdr[0])
        length = struct.unpack("!I", hdr[1:5])[0]
        payload = _recv_exact(sock, length - 4)
        if tag == "R":
            code = struct.unpack("!I", payload[:4])[0]
            if code != 0:
                raise RuntimeError(f"unexpected Postgres auth challenge {code}")
        elif tag == "E":
            raise RuntimeError(_pg_error(payload))
        elif tag == "Z":
            return


def _pg_query(sock, sql):
    q = sql.encode() + b"\0"
    sock.sendall(b"Q" + struct.pack("!I", 4 + len(q)) + q)
    rows = []
    while True:
        hdr = _recv_exact(sock, 5)
        tag = chr(hdr[0])
        length = struct.unpack("!I", hdr[1:5])[0]
        payload = _recv_exact(sock, length - 4)
        if tag == "D":
            ncols = struct.unpack("!H", payload[:2])[0]
            pos = 2
            row = []
            for _ in range(ncols):
                col_len = struct.unpack("!i", payload[pos:pos + 4])[0]
                pos += 4
                if col_len == -1:
                    row.append(None)
                else:
                    row.append(payload[pos:pos + col_len].decode("utf-8", errors="replace"))
                    pos += col_len
            rows.append(row)
        elif tag == "E":
            raise RuntimeError(_pg_error(payload))
        elif tag == "Z":
            return rows


def _pg_error(payload):
    parts = payload.split(b"\0")
    for p in parts:
        if p.startswith(b"M"):
            return p[1:].decode("utf-8", errors="replace")
    return "Postgres error"


def _recv_exact(sock, n):
    buf = bytearray()
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            raise RuntimeError("connection closed by egress door")
        buf.extend(chunk)
    return bytes(buf)


def _test_postgres():
    sock = socket.create_connection((host, port), timeout=10.0)
    try:
        _pg_startup(sock, username, database)
        ver_rows = _pg_query(sock, "SELECT 1, version()")
        version = ver_rows[0][1] if ver_rows and len(ver_rows[0]) > 1 else ""
        tbl_rows = _pg_query(
            sock,
            "SELECT table_schema || '.' || table_name FROM information_schema.tables "
            "WHERE table_schema NOT IN ('pg_catalog', 'information_schema') "
            "ORDER BY 1 LIMIT 200",
        )
        tables = [r[0] for r in tbl_rows if r and r[0]]
        sock.sendall(b"X\x00\x00\x00\x04")
        return version, tables
    finally:
        sock.close()


def _test_mysql():
    import pymysql
    con = pymysql.connect(host=host, port=port, user=username, password="door", database=database, connect_timeout=10)
    try:
        with con.cursor() as cur:
            cur.execute("SELECT 1, VERSION()")
            row = cur.fetchone()
            version = str(row[1]) if row and len(row) > 1 else ""
            cur.execute(
                "SELECT CONCAT(table_schema, '.', table_name) FROM information_schema.tables "
                "WHERE table_schema NOT IN ('mysql', 'information_schema', 'performance_schema', 'sys') "
                "ORDER BY 1 LIMIT 200"
            )
            tables = [str(r[0]) for r in cur.fetchall()]
            return version, tables
    finally:
        con.close()


t0 = time.monotonic()
try:
    if kind == "postgres":
        version, tables = _test_postgres()
    elif kind == "mysql":
        version, tables = _test_mysql()
    else:
        raise RuntimeError(f"unsupported connection kind: {kind}")
    latency_ms = int((time.monotonic() - t0) * 1000)
    print(json.dumps({
        "ok": True,
        "version": version,
        "message": f"Connected to {conn_name}",
        "latency_ms": latency_ms,
        "tables": tables,
    }))
except Exception as exc:
    latency_ms = int((time.monotonic() - t0) * 1000)
    print(json.dumps({
        "ok": False,
        "message": str(exc),
        "latency_ms": latency_ms,
        "tables": [],
    }))
    sys.exit(1)
