#!/usr/bin/env bash
# W0 spike 2 (docs/product/workflows-plan.md): do waiting steps hold an Airflow worker slot? Starts Airflow the way Loamz does with only 4 task slots,
# a fake Data server (in this script only) that answers a step "finished" after 25 seconds, and one Dag of 100 independent `LoamzStep` tasks.
# Pass: many more tasks wait (`deferred`, at least 20 at once, five times the slots) than there are slots, at most 4 are ever `running`, and all 100 succeed. Own folder and ports; never the dev stack.
#   scripts/airflow-deferral-spike.sh
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
. scripts/lib-airflow.sh
run=$(mktemp -d "${TMPDIR:-/tmp}/loamz-defer-XXXXXX")
free_port() { python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }
fake_port=$(free_port); af_port=$(free_port)
venv=${LOAMZ_CACHE:-$HOME/.cache/loamz}/airflow-venv
pids=()
cleanup() { for p in "${pids[@]}"; do kill -TERM -- -"$p" 2>/dev/null || kill "$p" 2>/dev/null || true; done; [ -n "${AIRFLOW_PID:-}" ] && kill -TERM -- -"$AIRFLOW_PID" 2>/dev/null || true; rm -rf "$run"; }
trap cleanup EXIT
# The fake Data server: POST /api/v1/airflow/steps makes a run; GET .../steps/{id} says finished 25 s after it was made.
python3 - "$fake_port" >"$run/fake.log" 2>&1 <<'PY' &
import http.server, json, sys, time, uuid
made = {}
class H(http.server.BaseHTTPRequestHandler):
    def _send(self, body):
        data = json.dumps(body).encode(); self.send_response(200); self.send_header("Content-Type", "application/json"); self.send_header("Content-Length", str(len(data))); self.end_headers(); self.wfile.write(data)
    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0))); rid = uuid.uuid4().hex; made[rid] = time.time(); self._send({"run_id": rid, "state": "queued"})
    def do_GET(self):
        rid = self.path.rsplit("/", 1)[-1]; done = time.time() - made.get(rid, time.time()) > 25
        self._send({"finished": done, "state": "succeeded" if done else "running"})
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
PY
pids+=($!)
# A Dag file in the shape the server writes (structure only): 100 independent steps.
python3 - "$run/airflow/dags" <<'PY'
import sys, pathlib
d = pathlib.Path(sys.argv[1]); d.mkdir(parents=True)
tasks = "\n".join(f"  - id: s{i}\n    uses: loamz_airflow.operators.LoamzStep\n    with:\n      pipeline: spike\n      step: s{i}" for i in range(100))
(d / "p_spike.yaml").write_text(f"$schema: https://airflow.apache.org/schemas/dag/2026-10-30.json\ndag_id: p_spike\nschedule: null\nstart_date: 2026-01-01T00:00:00+00:00\ncatchup: false\nmax_active_runs: 1\nis_paused_upon_creation: false\ntasks:\n{tasks}\n")
PY
export AIRFLOW__CORE__PARALLELISM=4 AIRFLOW__CORE__MAX_ACTIVE_TASKS_PER_DAG=100
airflow_start "$run/airflow" "$af_port" "http://127.0.0.1:$fake_port"
export AIRFLOW_HOME=$run/airflow PATH=$venv/bin:$PATH
for _ in $(seq 60); do airflow dags list 2>/dev/null | grep -q p_spike && break; sleep 2; done
airflow dags list 2>/dev/null | grep -q p_spike || { echo "spike: the Dag did not appear"; tail -20 "$run/airflow/airflow.log"; exit 2; }
airflow dags trigger p_spike >/dev/null 2>&1
python3 - "$run/airflow/airflow.db" <<'PY'
import sqlite3, sys, time
db = sys.argv[1]
def states():
    c = sqlite3.connect(db); rows = c.execute("select state, count(*) from task_instance where dag_id='p_spike' group by state").fetchall(); c.close(); return dict(rows)
peak_running, peak_deferred = 0, 0
end = time.time() + 150
while time.time() < end:
    s = states(); peak_running = max(peak_running, s.get("running", 0)); peak_deferred = max(peak_deferred, s.get("deferred", 0))
    if s.get("success", 0) == 100: break
    time.sleep(1)
s = states()
print({"final": s, "peak_running": peak_running, "peak_deferred": peak_deferred})
ok = s.get("success", 0) == 100 and peak_deferred >= 20 and peak_running <= 4
print("PASS  100 waiting steps on 4 slots: deferred, not running, all finished" if ok else "FAIL  waiting steps held slots or did not finish")
sys.exit(0 if ok else 1)
PY
