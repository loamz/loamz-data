#!/usr/bin/env bash
# Runs a heavy command (a build, the test suites, the smoke, the e2e) under one machine-wide lock, at low priority, so several people or
# agents on this computer never compile and test at the same moment. It waits its turn and says who it is waiting for.
#   scripts/heavy.sh make check
#   scripts/heavy.sh cargo test --workspace --test it -- compute::
# The lock is released when the command ends, even if the command started servers that keep running (they do not inherit it).
set -euo pipefail
LOCK="$HOME/.cache/loamz/heavy.lock"
export HEAVY_HOLDER="$HOME/.cache/loamz/heavy.holder"
mkdir -p "$HOME/.cache/loamz"
# Tests: SQLite databases in memory, not on disk, and not every core at once.
[ -d /dev/shm ] && export TMPDIR="${TMPDIR:-/dev/shm}"
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-8}"
if ! flock -n "$LOCK" true 2>/dev/null; then
  echo "heavy: waiting for: $(cat "$HEAVY_HOLDER" 2>/dev/null || echo 'another command')" >&2
fi
exec flock -o "$LOCK" bash -c '
  printf "%s (in %s, since %s, pid %s)\n" "$*" "$PWD" "$(date +%H:%M:%S)" "$$" > "$HEAVY_HOLDER"
  exec nice -n 10 "$@"' bash "$@"
