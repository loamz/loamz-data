#!/usr/bin/env bash
# Lists the slowest integration tests (the test time rule is about visibility: a test over 2 s needs a reason in a comment).
# It builds into its own folder because it needs an unstable test flag, so it never invalidates the normal build.
#   scripts/slowest.sh        the slowest ten, SQLite and PostgreSQL
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
export LOAMZ_TEST_POSTGRES_URL="${LOAMZ_TEST_POSTGRES_URL:-postgres://data:data-dev-only@127.0.0.1:55434/data}"
RUSTC_BOOTSTRAP=1 CARGO_TARGET_DIR="$PWD/target/slowest" scripts/heavy.sh cargo test --workspace --test it -- -Zunstable-options --report-time --include-ignored 2>&1 |
  grep -E "^test .* <[0-9.]+s>" | sed -E 's/.*<([0-9.]+)s>.*/\1 &/' | sort -rn | head -10 | cut -c1-160
