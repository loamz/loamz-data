#!/usr/bin/env bash
# The browser end-to-end test, as one command: start the dev stack from THIS worktree, run web/e2e/workflow.spec.mjs, and always stop what it
# started (no leftover servers). It takes the shared build lock, because the stack uses fixed ports (Keycloak only knows localhost:5180 and
# the server's 8020), so only one can run on this computer at a time. Run it once, at the end of a task.
#   scripts/e2e-run.sh
# Needs the dev stack's containers up and seeded (docker compose -f deploy/dev/compose.yml up -d; python3 deploy/dev/seed.py).
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
if [ -z "${HEAVY_INSIDE:-}" ]; then HEAVY_INSIDE=1 exec scripts/heavy.sh "$0" "$@"; fi
for port in 8020 5180; do
  if ss -ltn "sport = :$port" 2>/dev/null | grep -q LISTEN; then
    echo "e2e: port $port is in use by:" >&2
    ss -ltnp "sport = :$port" 2>/dev/null | tail -n +2 >&2
    echo "e2e: that is a leftover (or a stack you started by hand); stop it and run again." >&2
    exit 3
  fi
done
log=$(mktemp)
setsid scripts/dev.sh >"$log" 2>&1 &
stack=$!
stop() { kill -- "-$stack" 2>/dev/null || true; wait "$stack" 2>/dev/null || true; }
trap stop EXIT
for _ in $(seq 1 180); do
  curl -fs http://127.0.0.1:8020/readyz >/dev/null 2>&1 && curl -fs http://localhost:5180/ >/dev/null 2>&1 && break
  kill -0 "$stack" 2>/dev/null || { echo "e2e: the stack stopped; its log:" >&2; tail -20 "$log" >&2; exit 4; }
  sleep 1
done
node web/e2e/workflow.spec.mjs
