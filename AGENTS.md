# Instructions for coding agents

Loamz Data is a governed data platform in Rust (server, runner) with a React console. Read these first, in this order:

1. `CLAUDE.md`: what is where, and the rules the code keeps (written for Claude Code, true for anyone).
2. `CONTRIBUTING.md`: how to set up, test, and the code style (small files, `model.rs` pure, `service.rs`, `store.rs`, `api.rs`).
3. `docs/product/requirements.md` and `docs/proposals/`: what is built and what is planned. The requirement ids (G5, K4, …) are the
   spec; do not invent behavior the docs do not describe, and update them when you finish.

Rules that are easy to break:
- No backward compatibility and no stand-ins. Delete old code instead of keeping it working. Nothing in the product skips real sign-in.
- Every change that touches the API updates `specs/data/v1/openapi.yaml` (a test checks routes against it).
- The migration is one file, `server/server/migrations/0001_init.sql`, edited in place (nothing is deployed). If you need a table, add it
  at the end under a comment block of your own.
- A caller who may not see something gets 404, never 403. Every change and its audit entry are one transaction.
- **Tests take at most 2 minutes.** Run them under `timeout 120` (`full-check.sh` does; compiling is apart): longer means something hangs, so find it, do not wait. Start the services first (`docker compose -f deploy/dev/compose.yml up -d`): on WSL with mirrored networking a closed port on `127.0.0.1` hangs instead of refusing. While working run only the focused tests; the full check runs once. Add the fewest tests that prove the change, none that wait on a timeout or the network.
- No stand-ins: a feature is done only when a test runs the real thing. Never report a stub, a made-up result or a skipped check as built.
- Never print or commit a secret. Secrets live in OpenBao and are named by reference (`path#key`).
- Plain words in anything a user reads. The console never says "Data account"; say what the thing is.

Done means: `scripts/full-check.sh --quick` prints `result: PASS` (format, Clippy, tests on SQLite and PostgreSQL, web; about two minutes with a
warm build; start the stack first with `docker compose -f deploy/dev/compose.yml up -d`); for a change to compute, storage or the AI gateway
also `scripts/full-check.sh` (adds the SQL worker and the end-to-end smoke, on debug binaries); the docs you touched are updated; and you say plainly what
you did not do. Do not commit to `main`: work on your own branch. Run `make hooks` once in your worktree.

## Working with other agents on one machine

- The whole workflow is one page: `docs/process/workflow.md`. Tasks come as briefs in `tasks/`; read `tasks/README.md` first.
- Read `docs/proposals/0003-beta.md`: who owns what, and how a wave runs (write everything first, verify once).
- Every build or test goes through the shared lock: `scripts/heavy.sh make check`. Never run two heavy commands at once, and never open another worktree's folder in the editor.
- One branch and one worktree per task: `git worktree add ../loamz-data-<task> -b task/<task> main`. Do not merge to `main`; the lead does.
- Report with the report file: paste `~/.cache/loamz/reports/<commit>.txt` whole (`scripts/full-check.sh` writes it), never a summary you wrote or output copied from memory. A claim without that file will be re-run by the lead, and a block of test output that this repository cannot produce will be rejected.
- Builds are incremental: after the first compile of your worktree, an edit rebuilds in seconds. Never `touch`, `cargo clean` or build `--release` to "make sure"; that throws the cache away and costs minutes of every core. Keep one worktree per task and close the others.
- To run one subject fast: `scripts/heavy.sh cargo test --workspace --test it -- mlflow::` (the server's integration tests are one binary, `it`, with a module per subject).

## Stack (owner rule, 2026-12-12)

One backend language and one web stack, chosen for low memory and CPU use:

- **Backend: Rust.** Every server and service we write. No Go, and no new Python or Node services.
- **Web: TypeScript + React, built by Vite into static files** that Caddy or a Rust server serves. No Next.js, no server rendering, no Node at runtime.
- **Python only as an attachment:** the document reader, the tools we run (MLflow, Airflow, Superset) and user code in sandboxes. SDKs are written in their users' language.
