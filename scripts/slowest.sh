#!/usr/bin/env bash
# Report individual Rust test times without building a second copy of the suite.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
export LOAMZ_TEST_POSTGRES_URL="${LOAMZ_TEST_POSTGRES_URL:-postgres://data:data-dev-only@127.0.0.1:55434/data}"
log=$(mktemp)
trap 'rm -f "$log"' EXIT
scripts/heavy.sh cargo test --workspace --test it --no-run
code=0
scripts/heavy.sh timeout --kill-after=5s 120 env RUSTC_BOOTSTRAP=1 cargo test --workspace --test it -- \
  -Z unstable-options --format json --report-time --include-ignored >"$log" 2>&1 || code=$?
python3 scripts/test-timings.py "$log" --slowest 10 --failures
if [ "$code" != 0 ]; then
  awk '!/^\{ "type":/' "$log" | tail -10 >&2
fi
exit "$code"
