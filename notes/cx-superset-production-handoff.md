# Handoff for Superset production

## Decisions

- Redis holds one-hour dashboard filter state and Explore form state. The namespace uses the full signed workspace, person and role, with separate keys for the two types of state. Shared rate-limit counters live in Redis too. The Redis password is supplied by file reference.
- Superset's query keys include the user and its own row filters. Loamz applies additional row filters, masks and grant checks when it executes SQL. Since a Superset cache hit would skip those checks, there is no stored result for chart queries, native filter options, governed metadata, or SQL Lab. A policy or grant change takes effect the next time the query runs.
- The SQL driver stops waiting at 90 seconds and gives the user the Loamz run ID. The run can continue within Loamz's existing limits. Superset's SQL Lab and web have 105 seconds, the door has 120 seconds, and it reuses a five-minute viewer token for up to three minutes. Celery would need a background credential capable of speaking for arbitrary viewers, so it stays off.
- The native dashboard ZIP tool runs on the Superset host under a deployment operator. It checks the bundle against the workspace's existing database UUID and updates dashboards by UUID. Existing associated assets are preserved so that importing a dashboard does not reconfigure its database. For chart or dataset changes use new asset UUIDs. Restore the Superset metadata database to carry the same UUID to a replacement server.
- Superset user names that would exceed its username limit now use a digest of the complete person and workspace pair. Existing development metadata made with the old truncated names can still hold old ownership assignments.

## Deployment role

Changes in `loamz-deploy` are uncommitted. Files changed under `roles/superset/` are:

- `README.md`, `defaults/main.yml`, `tasks/main.yml`, `tasks/redis.yml`
- `templates/settings.env.j2`, `templates/superset.service.j2`, `templates/redis.conf.j2`, `templates/superset-redis.service.j2`
- `files/superset_config.py`, `files/superset-dashboards.py`, `files/loamz_superset/cache.py`, `files/loamz_superset/security.py`, `files/sdk/src/loamz/sqlalchemy/dbapi.py`

The role passed `ansible-lint --offline --profile basic -x 'var-naming[no-role-prefix]' roles/superset`. The exemption keeps the existing inventory variable names. Ansible rendered the Redis configuration and Redis ran it in a disposable container.

```text
Rendered deploy Redis config: loopback bind, NOAUTH without key, PONG with key, persistence off
```

The disposable Ubuntu container could not boot systemd. `timeout 5 docker exec "$name" systemctl is-system-running --wait` exited 137, and Docker reported `state=exited exit=255 error=`. The complete role apply, service restart and PostgreSQL metadata setup under systemd remain unverified. The SDK tests exercised the 90-second deadline with a controlled clock and verified that waiting ends without resubmitting the statement. The shared dev UI was left running while the headless tests used separate processes.

## Checks

The isolated cache smoke ran through the real Data door and gVisor. It started its own Superset and Redis processes. The final headless upgrade spike passed on Superset 7.0.0 with `all checks held`.

```text
main.rows: 2 rows
Redis filter state: Ana reads her key; Bob gets 404 for the same key
Same chart and workspace: Ana sees 2 rows twice; Bob sees only his 1 governed row
Changed the Loamz row policy: Bob's next identical query returns 0 rows
Redis contains expiring UI state and shared rate counters
Exported 1 dashboard IDs
Imported dashboards by UUID
Imported dashboards by UUID
Native export and two imports restored the title and kept the original dashboard, chart and dataset IDs
```

The focused SQLAlchemy suite passed all nine tests, including the deadline and terminal timeout cases. Neither browser rendering nor a wall-clock 90-second wait was part of these checks. The final repository gate is `scripts/full-check.sh --quick`.

### SDK output

```text
.........                                                                [100%]
9 passed in 0.12s
```

### Repository quick check

```text
loamz-data full-check 2026-11-28T10:36:54Z
tree: task/cx-superset-production db67b355
mode: quick
fmt                    exit 0      0s
clippy                 exit 0    199s
services               exit 0      0s
build-tests            exit 0    149s
test-sqlite            exit 0    138s
  tests: 442 passed, 0 failed
test-postgres          exit 0     73s
  tests: 411 passed, 0 failed
web                    exit 0      8s
result: PASS  (full output: /dev/shm/tmp.Yxwk27TWl1)
```
