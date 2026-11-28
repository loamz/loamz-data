#!/usr/bin/env bash
# The tests leave databases behind (a file in /tmp per SQLite test, a database named t_<id> per PostgreSQL test). Remove the old ones.
# Only throwaway database names on the configured test server are selected.
set -uo pipefail
for dir in /tmp /dev/shm; do find "$dir" -maxdepth 1 \( -name 'loamz-data-test-*' -o -name 'loamz-data-test-*-wal' -o -name 'loamz-data-test-*-shm' \) -mmin +30 -delete 2>/dev/null; done
url="${LOAMZ_TEST_POSTGRES_URL:-postgres://data:data-dev-only@127.0.0.1:55434/data}"
command -v psql >/dev/null || exit 0
psql -X "$url" -q >/dev/null 2>&1 <<'SQL'
SELECT format('DROP DATABASE %I WITH (FORCE)', datname)
FROM pg_database WHERE datname ~ '^t_[0-9a-f]{32}$'
\gexec
SQL
exit 0
