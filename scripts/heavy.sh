#!/usr/bin/env bash
# Runs a heavy command (a build, the test suites) under one machine-wide lock, at low priority, so several people or agents working on this
# computer never compile and test at the same moment. It waits its turn.
#   scripts/heavy.sh make check
#   scripts/heavy.sh cargo test -p loamz-data-server --test it -- compute::
set -euo pipefail
mkdir -p "$HOME/.cache/loamz"
# Every worktree builds into the main checkout's target folder, so the dependencies (most of the compile time and 10 to 60 GB each) are
# built once, not once per worktree. The lock below is what makes sharing safe.
if [ -z "${CARGO_TARGET_DIR:-}" ] && common=$(git rev-parse --git-common-dir 2>/dev/null); then
  export CARGO_TARGET_DIR="$(cd "$common/.." && pwd)/target"
fi
exec flock "$HOME/.cache/loamz/heavy.lock" nice -n 10 "$@"
