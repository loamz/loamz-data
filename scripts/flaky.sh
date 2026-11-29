#!/usr/bin/env bash
# Repeats tests of one subject many times at once, to find a race that only shows under load. A flaky test is a bug: do not retry it until
# it is green; find the cause, or leave it failing with a finding.
#   scripts/flaky.sh pipelines::only_the_operators_key            50 runs, 8 at a time
#   scripts/flaky.sh mlflow:: 100
# PostgreSQL tests run too (the dev instance from deploy/dev/compose.yml).
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
subject=${1:?usage: scripts/flaky.sh <test-name-filter> [runs]}
runs=${2:-50}
export LOAMZ_TEST_POSTGRES_URL="${LOAMZ_TEST_POSTGRES_URL:-postgres://data:data-dev-only@127.0.0.1:55434/data}"
scripts/heavy.sh cargo test --workspace --test it --no-run >/dev/null 2>&1
bin=$(scripts/heavy.sh cargo test --workspace --test it --no-run 2>&1 | grep -o 'target/debug/deps/it-[0-9a-f]*' | tail -1)
[ -x "$bin" ] || { echo "no test binary built"; exit 2; }
out=$(mktemp -d)
seq 1 "$runs" | xargs -P 8 -I{} bash -c '"$0" "$1" --include-ignored >"$2/run-{}.log" 2>&1 || echo "FAILED run {}" >>"$2/failed"' "$bin" "$subject" "$out"
if [ -f "$out/failed" ]; then
  echo "$(wc -l <"$out/failed") of $runs runs failed ($subject); first failure:"
  grep -h -E "panicked|left:|right:" "$out"/run-*.log | sort | uniq -c | sort -rn | head -6
  echo "logs: $out"
  exit 1
fi
echo "$subject: $runs runs, no failure"
