# Make the test suite fast (branch task/cx-fast-tests)

Read `tasks/README.md`, `CLAUDE.md` (the 2-minute rule), `scripts/full-check.sh`, `scripts/heavy.sh`. Worktree `../loamz-data-cx-fast-tests`. Tests only, no product behaviour.

## Why
The full check's SQLite run took 138 s and the Postgres run up to 246 s, over the 2-minute rule, with about 170 scenarios each run twice (the `both!`
macro) plus unit tests. Part is machine contention; part is the suite. The owner asked why there are so many tests and wants it fast.

## Do
1. **Measure, do not guess.** Use `cargo nextest` (open source, per-test times, each test its own process, better parallelism) if it fits; else
   libtest's `--report-time` with `-Zunstable-options`. Write the slowest 30 tests and the setup cost (per-test database, server start, RSA key
   generation, Postgres database creation, MLflow fakes) in `notes/cx-fast-tests-handoff.md`, with times.
2. **Cut the fixed costs first:** share what can be shared safely (the RSA test keys already are; check Postgres database creation, migrations run
   per test: a template database copy is much faster than migrating each time; SQLite in memory; the server and `FakeMlflow` start-up).
3. **Then the slow tests:** remove sleeps and polling in favour of the test's own clock or a signal; split a test that proves five things only if each
   part is slow alone; delete a test only when another one proves the same thing (name which), never a security or isolation test.
4. **Budget:** `full-check.sh` prints each stage's time and **fails a stage over 120 s** naming the 10 slowest tests; target SQLite under 60 s and
   Postgres under 90 s on this machine when nothing else runs. Wire nextest into `full-check.sh` and `make` if you adopt it (`docs/process/` note).
5. Keep both databases: the portable-SQL rule needs them. Do not weaken `tests/it/isolation.rs`.

## Done means
Before and after times in the handoff, `scripts/full-check.sh --quick` passes within the budget, test counts before and after (deleted tests
listed with the reason). Short commit subjects, no trailers; do not merge; do not touch the dev stack on 8020, 5180, 8097, 5100, 8095.
