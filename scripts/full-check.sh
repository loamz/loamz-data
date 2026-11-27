#!/usr/bin/env bash
# One command for "is this tree good?": every stage, its time, its exit code, and a report that cannot be talked around.
#   scripts/full-check.sh            lint, tests on SQLite and PostgreSQL, web, worker, end-to-end smoke (about 3 minutes)
#   scripts/full-check.sh --quick    lint, tests on SQLite and PostgreSQL, web (about 2 minutes, with a warm build)
# The report goes to stdout and to ~/.cache/loamz/reports/<commit>.txt. Paste that file, whole, when you say a tree passes.
# PostgreSQL: the dev instance from deploy/dev/compose.yml (LOAMZ_TEST_POSTGRES_URL overrides it). Stages stop at the first failure.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)"
quick=0; [ "${1:-}" = "--quick" ] && quick=1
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
  "$@" > "$log/$name.log" 2>&1; local code=$?
  printf '%-22s exit %-3s %4ss\n' "$name" "$code" "$((SECONDS - t0))" | tee -a "$report"
  if [ $code != 0 ]; then
    failed=1
    echo "--- $name: the last lines of its output ---" | tee -a "$report"
    grep -E "^(error|warning)|FAILED|panicked|failed|Diff in" -A3 "$log/$name.log" | head -40 | tee -a "$report"
    tail -5 "$log/$name.log" | tee -a "$report"
  fi
}
summary() { grep -hE "test result|Tests " "$log/$1.log" 2>/dev/null | awk '{p+=$4; f+=$6} END {print "  tests: " p " passed, " f " failed"}' | tee -a "$report"; }

scripts/test-clean.sh > /dev/null 2>&1
stage fmt        cargo fmt --check
stage clippy     scripts/heavy.sh cargo clippy --workspace --all-targets -- -D warnings
# Running tests takes at most 2 minutes (compiling them is apart): a run that takes longer is hung, and fails. First the services must
# answer: with WSL's mirrored networking a closed port on 127.0.0.1 hangs instead of refusing, so a stopped service looks like slow tests.
stage services bash -c 'for p in 55434 9000; do timeout 2 bash -c "</dev/tcp/127.0.0.1/$p" 2>/dev/null || { echo "failed: nothing answers on 127.0.0.1:$p: docker compose -f deploy/dev/compose.yml up -d"; exit 1; }; done'
stage build-tests scripts/heavy.sh cargo test --workspace --no-run
stage test-sqlite scripts/heavy.sh timeout 120 cargo test --workspace; [ $failed = 0 ] && summary test-sqlite
stage test-postgres scripts/heavy.sh timeout 120 cargo test --workspace --test it -- --include-ignored; [ $failed = 0 ] && summary test-postgres
stage web        bash -c 'cd web && pnpm exec tsc --noEmit && pnpm test'
if [ $quick = 0 ]; then
  # The smoke runs the debug binaries the tests already built (no slow optimized build); the SQL worker is built once and copied beside them.
  stage build    scripts/heavy.sh cargo build -p loamz-data-server -p loamz-runner
  stage worker   bash -c 'scripts/heavy.sh make worker && mkdir -p target/debug && cp target/release/loamz-worker target/release/libduckdb.so target/debug/'
  stage smoke    bash -c 'python3 deploy/dev/seed.py >/dev/null 2>&1; LOAMZ_BIN_DIR=target/debug python3 scripts/compute-smoke.py'
  [ $failed = 0 ] && tail -1 "$log/smoke.log" | tee -a "$report"
fi
echo "result: $([ $failed = 0 ] && echo PASS || echo FAIL)  (full output: $log)" | tee -a "$report"
exit $failed
