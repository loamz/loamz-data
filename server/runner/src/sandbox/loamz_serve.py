"""Runs inside the serving sandbox: starts MLflow's scoring server on loopback, and carries the runner's calls to it.

The sandbox has no network, so the runner cannot reach the scorer's loopback port. This process connects *out* to a Unix socket the
runner opened in a folder it mounted here (the same kind of private socket the SQL doors use), and answers on each connection one
request at a time. It takes no address, path or header from the runner: a ping is always GET /ping and a call is always
POST /invocations with a JSON body, both to 127.0.0.1. Nothing it receives is written to the log.

Frames (all numbers big-endian):
  request  = op u8 (0 ping, 1 call) | time limit in ms u32 | body length u32 | body
  response = kind u8 (0 answered, 1 timed out, 2 failed) | status u16 | body length u32 | body
"""

import http.client
import os
import socket
import struct
import subprocess
import sys
import threading
import time

RELAY = "/inputs/relay/relay.sock"
MODEL = "/inputs/model"
HOST = "127.0.0.1"
PORT = 5000
CONNECTIONS = 8
MAX_BODY = 4 << 20
MAX_WAIT_MS = 120_000

REQUEST = struct.Struct(">BII")
RESPONSE = struct.Struct(">BHI")
PING, CALL = 0, 1
ANSWERED, TIMED_OUT, FAILED = 0, 1, 2


def read_exactly(sock, count):
    data = bytearray()
    while len(data) < count:
        chunk = sock.recv(min(65536, count - len(data)))
        if not chunk:
            return None
        data += chunk
    return bytes(data)


def reply(sock, kind, status=0, body=b""):
    sock.sendall(RESPONSE.pack(kind, status, len(body)) + body)


def score(op, limit_ms, body):
    """One request to the scorer, within the time limit. Returns (kind, status, body)."""
    deadline = time.monotonic() + min(limit_ms, MAX_WAIT_MS) / 1000
    conn = http.client.HTTPConnection(HOST, PORT, timeout=max(0.05, deadline - time.monotonic()))
    try:
        if op == PING:
            conn.request("GET", "/ping")
        else:
            conn.request("POST", "/invocations", body=body, headers={"Content-Type": "application/json"})
        answer = conn.getresponse()
        data = bytearray()
        while len(data) <= MAX_BODY:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                return TIMED_OUT, 0, b""
            conn.sock.settimeout(remaining)
            chunk = answer.read(65536)
            if not chunk:
                break
            data += chunk
        if len(data) > MAX_BODY:
            return FAILED, 0, b""
        return ANSWERED, answer.status, bytes(data)
    except TimeoutError:
        return TIMED_OUT, 0, b""
    except (OSError, http.client.HTTPException):
        return FAILED, 0, b""
    finally:
        conn.close()


def answer_connection(sock):
    while True:
        head = read_exactly(sock, REQUEST.size)
        if head is None:
            return
        op, limit_ms, length = REQUEST.unpack(head)
        if op not in (PING, CALL) or length > MAX_BODY:
            reply(sock, FAILED)
            return
        body = read_exactly(sock, length)
        if body is None:
            return
        reply(sock, *score(op, limit_ms, body))


def keep_connected():
    while True:
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        try:
            sock.connect(RELAY)
            answer_connection(sock)
        except OSError:
            pass
        finally:
            sock.close()
        time.sleep(0.2)


def main():
    scorer = subprocess.Popen(
        ["mlflow", "models", "serve", "-m", MODEL, "--env-manager", "local", "--host", HOST, "--port", str(PORT)],
        stdin=subprocess.DEVNULL,
    )
    for _ in range(CONNECTIONS):
        threading.Thread(target=keep_connected, daemon=True).start()
    code = scorer.wait()
    print(f"the model server stopped with exit code {code}", file=sys.stderr, flush=True)
    os._exit(code or 1)


if __name__ == "__main__":
    main()
