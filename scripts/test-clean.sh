#!/usr/bin/env bash
# The tests leave databases behind (a file in /tmp per SQLite test, a database named t_<id> per PostgreSQL test). Remove the old ones.
# Only the dev PostgreSQL from deploy/dev/compose.yml is touched, and only databases the tests made.
set -uo pipefail
for dir in /tmp /dev/shm; do find "$dir" -maxdepth 1 \( -name 'loamz-data-test-*' -o -name 'loamz-data-test-*-wal' -o -name 'loamz-data-test-*-shm' \) -mmin +30 -delete 2>/dev/null; done
url="${LOAMZ_TEST_POSTGRES_URL:-postgres://data:data-dev-only@127.0.0.1:55434/data}"
command -v psql >/dev/null || exit 0
psql "$url" -Atc "select datname from pg_database where datname ~ '^t_[0-9a-f]{32}$'" 2>/dev/null |
  while read -r db; do psql "$url" -qc "drop database if exists $db with (force)" >/dev/null 2>&1; done
exit 0
