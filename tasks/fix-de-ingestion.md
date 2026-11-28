# Ingestion: fix before it can merge (branch task/de-ingestion)

The lead reviewed `a2133b62..9b2512bf`. **Not merged.** The structure is good (one door file, password kept in the runner for Postgres, real
Postgres smoke). These must be fixed, in this order, on the same branch. First `git merge main` (it has moved a lot).

## Blockers
1. **Anyone who can run a job can use any connection.** `POST /jobs` accepts `connections: [name]` and `submit_ingest` reads the connection with no
   check; `ensure_exist` only checks the name exists. So any engineer runs arbitrary Python as the admin's database user and reads or writes the whole
   external database. Fix: a connection is a governed object with a grant, as Databricks' `USE CONNECTION`: only `iam::service` decides (a
   `USE_CONNECTION` privilege on a catalog-like securable, or the same machinery secrets-for-jobs use if you show it fits). Admins grant it; check it at
   submit (jobs, ingest, schedules, pipeline steps, functions: every path that can set `connections`) **and again at lease** as the person; a run's
   token narrowing and delegated (agent) identities apply. Without it the answer is 404. Test: a member without the grant gets 404 on `/jobs` with
   `connections`, on `/ingest`, and a grant revoked between submit and lease stops the run.
2. **No TLS to the database.** The proxy answers `N` to the client and connects upstream in plain text, so rows, and with cleartext auth the
   password, cross the network readable, and most managed Postgres refuse it. The proxy speaks TLS upstream (rustls, verify the name and chain;
   a connection may carry its own CA). Plain text only if an admin sets it on a connection to a private address. Never send a cleartext password
   without TLS.
3. **SCRAM is not safe as written:** the client nonce is the process id (predictable) and the server's final signature is never checked. Use a random
   nonce and verify `v=`; or use a maintained implementation (`postgres-protocol::authentication::sasl` does both): open source first, do not hand-roll
   PBKDF2 and base64. The handoff and module comment claim MD5: it is not there; remove the claim or the need.
4. **MySQL cannot work and is offered:** the job connects with the password `door` and the proxy only authenticates Postgres. Remove `mysql` from the
   kinds, the console and the docs until the proxy does it and a real MySQL proves it.
5. **403 is returned** to members on get, create and test. The rule is 404 for what a person may not do or see (`CLAUDE.md`). Fix routes and tests.

## Also
- Never allow link-local (`169.254.0.0/16`, `fe80::/10`: cloud metadata) or `0.0.0.0/8`, even if listed in `allowed_hosts`. Check NAT64 and
  `::ffff:` forms. Test the rules as a table.
- Rename `0204_connections.sql`: `0204` is now `0204_system_tables.sql` on main (use `0230`).
- The test result is written to the row without audit; a run of `/test` is a change: audit it in one `Uow`.
- Two admins creating the same name at once: the vault is written before the row is taken, so the loser overwrites the winner's password. Insert first.
- Your handoff says what the console showed as ana and bob, but every late Playwright run in your log exited 1. Rerun it, and write only what passed.
- `loamz-deploy` has other uncommitted work; leave your policy change there uncommitted and say so in the handoff.

## Done means
`scripts/full-check.sh --quick` passes on the merged branch; the gVisor egress test passes (add: TLS upstream, and a refused connection without the
grant in the server test); `scripts/ingest-smoke.py` green against a Postgres with TLS (or say plainly what you could not do). Update the handoff.
Commit; do not merge.
