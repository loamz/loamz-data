#!/usr/bin/env bash
# One command for "is this tree good?": every stage, its time, its exit code, and a report that cannot be talked around.
#   scripts/full-check.sh            lint, tests on SQLite and PostgreSQL, web, worker, end-to-end smoke (about 3 minutes)
#   scripts/full-check.sh --quick    lint, tests on SQLite and PostgreSQL, web (about 2 minutes, with a warm build)
#   scripts/full-check.sh --quick --no-web  server checks only
#   Add --no-test-clean to leave existing test databases alone.
# The report goes to stdout and to ~/.cache/loamz/reports/<commit>.txt. Paste that file, whole, when you say a tree passes.
# PostgreSQL: the dev instance from deploy/dev/compose.yml (LOAMZ_TEST_POSTGRES_URL overrides it). Stages stop at the first failure.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)"
quick=0
web=1
clean=1
for arg in "$@"; do
  case $arg in
    --quick) quick=1 ;;
    --no-web) web=0 ;;
    --no-test-clean) clean=0 ;;
    *) printf 'Unknown option: %s\n' "$arg" >&2; exit 2 ;;
  esac
done
export LOAMZ_TEST_POSTGRES_URL="${LOAMZ_TEST_POSTGRES_URL:-postgres://data:data-dev-only@127.0.0.1:55434/data}"
# The tests make hundreds of throwaway databases: keep the SQLite ones in memory, and keep the test run from taking every core at once.
[ -d /dev/shm ] && export TMPDIR=/dev/shm
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-8}"
mkdir -p "$HOME/.cache/loamz/reports"
sha=$(git rev-parse --short HEAD); dirty=""; [ -n "$(git status --porcelain)" ] && dirty=" +uncommitted changes"
report="$HOME/.cache/loamz/reports/$sha.txt"
log=$(mktemp -d)
{ echo "loamz-data full-check $(date -u +%FT%TZ)"; echo "tree: $(git rev-parse --abbrev-ref HEAD) $sha$dirty"; echo "mode: $([ $quick = 1 ] && echo quick || echo full)"; } | tee "$report"
failed=0
stage() { # name, command...
  local name=$1; shift
  [ $failed = 0 ] || { printf '%-22s %s\n' "$name" "skipped" | tee -a "$report"; return; }
  local t0=$SECONDS
  "$@" > "$log/$name.log" 2>&1 9>&-; local code=$?
  printf '%-22s exit %-3s %4ss\n' "$name" "$code" "$((SECONDS - t0))" | tee -a "$report"
  if [ "$code" = 124 ]; then
    echo "  Stage exceeded its runtime budget (shared lock wait excluded)." | tee -a "$report"
  fi
  case $name in
    test-sqlite|test-postgres)
      if [ "$code" = 0 ]; then
        python3 scripts/test-timings.py "$log/$name.log" | tee -a "$report"
      else
        python3 scripts/test-timings.py "$log/$name.log" --slowest 10 --failures | tee -a "$report"
      fi
      ;;
  esac
  if [ "$code" != 0 ]; then
    failed=1
    echo "--- $name: the last lines of its output ---" | tee -a "$report"
    # Rust test failures and partial timing logs are already summarized above.
    awk '!/^\{ "type":/ && (/^(error|warning)/ || /FAILED|panicked|failed|Diff in/)' "$log/$name.log" | head -25 | tee -a "$report"
    awk '!/^\{ "type":/' "$log/$name.log" | tail -5 | tee -a "$report"
  fi
}

# The machine-wide build lock (scripts/heavy.sh) is taken once for cleaning, building and running the tests, so that nobody else's build
# lands between our build and our tests (it would force a rebuild and the tests would time out while compiling). Waiting for it is not
# part of any stage's time; the stages do not pass the lock on to the programs they start.
hold_heavy() {
  local lock="$HOME/.cache/loamz/heavy.lock" holder="$HOME/.cache/loamz/heavy.holder"
  exec 9>"$lock"
  if ! flock -n 9; then echo "heavy: waiting for: $(cat "$holder" 2>/dev/null || echo 'another command')" >&2; flock 9; fi
  printf '%s (in %s, since %s, pid %s)\n' "scripts/full-check.sh" "$PWD" "$(date +%H:%M:%S)" "$$" > "$holder"
}
release_heavy() { exec 9>&-; }

stage fmt        cargo fmt --check
stage clippy     scripts/heavy.sh cargo clippy --workspace --all-targets -- -D warnings
# Running tests takes at most 2 minutes (compiling them is apart): a run that takes longer is hung, and fails. First the services must
# answer: with WSL's mirrored networking a closed port on 127.0.0.1 hangs instead of refusing, so a stopped service looks like slow tests.
stage services timeout 10 python3 -c '
import os
import socket
import sys
from urllib.parse import urlsplit

services = (
    (os.environ["LOAMZ_TEST_POSTGRES_URL"], 5432),
    (os.environ.get("LOAMZ_TEST_STS_ENDPOINT", "http://127.0.0.1:9000"), 80),
)
for url, default_port in services:
    address = urlsplit(url)
    port = address.port or (443 if address.scheme == "https" else default_port)
    try:
        with socket.create_connection((address.hostname, port), timeout=2):
            pass
    except OSError:
        sys.exit(f"nothing answers on {address.hostname}:{port}; start the test services")
'
[ $failed = 0 ] && hold_heavy
if [ $clean = 1 ]; then
  stage test-clean timeout --kill-after=5s 120 scripts/test-clean.sh
else
  printf '%-22s %s\n' test-clean 'skipped (--no-test-clean)' | tee -a "$report"
fi
# The same RUSTC_BOOTSTRAP as the test stages below: a different value makes cargo rebuild everything, and the tests then time out compiling.
stage build-tests nice -n 10 env RUSTC_BOOTSTRAP=1 cargo test --workspace --no-run
timings=(-Z unstable-options --format json --report-time)
stage test-sqlite nice -n 10 timeout --kill-after=5s 120 env RUSTC_BOOTSTRAP=1 cargo test --workspace -- "${timings[@]}"
# SQLite cases already ran above. Run every opt-in integration case once.
stage test-postgres nice -n 10 timeout --kill-after=5s 120 env RUSTC_BOOTSTRAP=1 cargo test --workspace --test it -- "${timings[@]}" --ignored
release_heavy
if [ $web = 1 ]; then
  stage web      timeout --kill-after=5s 120 bash -ec 'cd web && pnpm exec tsc --noEmit && pnpm test'
else
  printf '%-22s %s\n' web 'skipped (--no-web)' | tee -a "$report"
fi
if [ $quick = 0 ]; then
  # The smoke runs the debug binaries the tests already built (no slow optimized build); the SQL worker is built once and copied beside them.
  stage build    scripts/heavy.sh cargo build -p loamz-data-server -p loamz-runner
  stage worker   bash -c 'scripts/heavy.sh make worker && mkdir -p target/debug && cp target/release/loamz-worker target/release/libduckdb.so target/debug/'
  stage smoke    timeout --kill-after=5s 120 bash -c 'python3 deploy/dev/seed.py >/dev/null 2>&1; LOAMZ_BIN_DIR=target/debug python3 scripts/compute-smoke.py'
  [ $failed = 0 ] && tail -1 "$log/smoke.log" | tee -a "$report"
fi
echo "result: $([ $failed = 0 ] && echo PASS || echo FAIL)  (full output: $log)" | tee -a "$report"
exit $failed
