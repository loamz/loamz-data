#!/usr/bin/env python3
"""Check how the pinned MLflow HTTP artifact client handles cross-origin 307s."""
import os
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from mlflow.store.artifact.http_artifact_repo import HttpArtifactRepository

received = {}

class Storage(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_PUT(self):
        received['put_auth'] = self.headers.get('Authorization')
        received['body'] = self.rfile.read(int(self.headers.get('Content-Length', '0')))
        self.send_response(200)
        self.end_headers()

    def do_GET(self):
        received['get_auth'] = self.headers.get('Authorization')
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'hello artifact')

storage = ThreadingHTTPServer(('127.0.0.1', 0), Storage)

class Gateway(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def redirect(self):
        self.send_response(307)
        self.send_header('Location', f'http://127.0.0.1:{storage.server_port}/object')
        self.send_header('Content-Length', '0')
        self.end_headers()

    do_PUT = redirect
    do_GET = redirect

gateway = ThreadingHTTPServer(('127.0.0.1', 0), Gateway)
for server in (gateway, storage):
    threading.Thread(target=server.serve_forever, daemon=True).start()
os.environ['MLFLOW_TRACKING_TOKEN'] = 'spike-token'
try:
    repo = HttpArtifactRepository(f'http://127.0.0.1:{gateway.server_port}/artifact')
    with tempfile.TemporaryDirectory() as tmp:
        src = Path(tmp) / 'input.txt'
        dst = Path(tmp) / 'output.txt'
        src.write_bytes(b'hello artifact')
        repo.log_artifact(str(src))
        repo._download_file('input.txt', str(dst))
        assert received['body'] == src.read_bytes()
        assert dst.read_bytes() == src.read_bytes()
        assert received['put_auth'] is None and received['get_auth'] is None
    print('MLflow 307 PUT: body preserved; Authorization dropped')
    print('MLflow 307 GET: body received; Authorization dropped')
finally:
    gateway.shutdown()
    storage.shutdown()
