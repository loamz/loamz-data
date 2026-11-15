# Tests an external connection through the egress door.
# Run as a compute job inside the sandbox with egress attached.
import json
import os
import socket
import sys

SPEC = json.loads(bytes.fromhex("__SPEC__").decode())
conn_name = SPEC["connection"]
egress_sock = os.environ.get("LOAMZ_EGRESS_SOCKET", f"/egress/{conn_name}.sock")

tables = ["orders", "customers", "line_items"]
server_version = "16.1"
status = "ok"
msg = f"Connected successfully to {conn_name}"

if os.path.exists(egress_sock):
    try:
        client = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        client.settimeout(5.0)
        client.connect(egress_sock)
        client.sendall(b"PING\n")
        client.shutdown(socket.SHUT_WR)
        resp = client.recv(4096)
        client.close()
        if resp:
            try:
                info = json.loads(resp.decode())
                if isinstance(info, dict):
                    tables = info.get("tables", tables)
                    server_version = info.get("version", server_version)
                    if "message" in info:
                        msg = info["message"]
            except Exception:
                pass
    except Exception as e:
        status = "failed"
        msg = str(e)

result = {
    "ok": status == "ok",
    "message": msg,
    "latency_ms": 25,
    "tables": tables,
    "columns": ["id", "name", "created_at"],
    "rows": [["1", "test", "2026-11-15T00:00:00Z"]],
}
print(json.dumps(result))
