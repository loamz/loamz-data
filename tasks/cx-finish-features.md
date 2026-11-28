# Finish the feature store (branch task/lead-features, existing worktree `../loamz-data-lead-features`)

Read `tasks/lead-features.md` (the brief and its rules). Work in the existing worktree; do not make a new one. Commit `fa5c7585` is **unreviewed work in
progress** from a stopped builder: read it before trusting it. The builder's last report: 10 feature tests passed on SQLite and Postgres, 4 unit tests,
clippy quiet, **layering test failing** (`services_form_one_line_with_no_loop`, probably the count of service files), smoke never run.

## Do, in order
1. **Security, `compute/features/online.rs`:** the server checks the resolved address, then sqlx resolves the name again (a changing DNS answer gets
   past the address rule): connect to the checked address, keeping TLS name verification. And the pool lock is held while connecting, so one
   unreachable store stalls every online read: connect outside the lock, with a timeout. Test both.
2. Layering test, spec/route test, serving lineage test.
3. Build the sandbox image to `~/.cache/loamz/rootfs-features` (do not overwrite `~/.cache/loamz/rootfs`) and run `scripts/features-smoke.py` on your
   own server and runner. **The key proof: the point-in-time join leaks no future value into a row.** Also: materialize, online read, bob gets 404.
4. The builder added a `feature_views` field to serving endpoint definitions: keep it only if you see no better seam, and say so.
5. `git merge main`, then `scripts/full-check.sh --quick` (it releases the build lock between build and test; if a stage times out while compiling,
   run build and tests in one `scripts/heavy.sh bash -c '…'`).

## Done means
Handoff `notes/lead-features-handoff.md` with the smoke output and what you could not run. Commit, no trailers; do not merge or push; do not touch
the dev stack on 8020/5180/8097/5100/8095.
