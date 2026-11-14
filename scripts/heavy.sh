#!/usr/bin/env bash
# Runs a heavy command (a build, the test suites) under one machine-wide lock, at low priority, so several people or agents working on this
# computer never compile and test at the same moment. It waits its turn.
#   scripts/heavy.sh make check
#   scripts/heavy.sh cargo test -p loamz-data-server --test it -- compute::
set -euo pipefail
mkdir -p "$HOME/.cache/loamz"
# Tests: SQLite databases in memory, not on disk, and not every core at once.
[ -d /dev/shm ] && export TMPDIR="${TMPDIR:-/dev/shm}"
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-8}"
exec flock "$HOME/.cache/loamz/heavy.lock" nice -n 10 "$@"
