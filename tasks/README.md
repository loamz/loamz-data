# Task briefs

One file per goal. The lead writes the brief; an agent is started with one line: `Do tasks/<name>.md.` Nothing else is pasted.

## Rules for every task (the brief does not repeat them)

- Work in your own worktree and branch: `git worktree add ../loamz-data-<name> -b task/<name> main`, then `make hooks`. Never merge, never push.
- Decisions in the brief are final. Do not ask design questions. If something blocks you, write the exact command and its error at the top of
  your todo file and stop; otherwise keep going.
- **Keep a todo file** `notes/<name>-todo.md` with every deliverable as `- [ ]`. After every commit, re-read it and start the next unchecked line.
  Ending your turn with an unchecked line is a failure of the task. Stop only when all lines are checked and the check below printed `PASS`.
- **Tests take at most 2 minutes.** Run them under `timeout 120` (`full-check.sh` does; compiling is apart): longer means something hangs, so find it, do not wait. Start the services first (`docker compose -f deploy/dev/compose.yml up -d`): on WSL with mirrored networking a closed port on `127.0.0.1` hangs instead of refusing. While working run only the focused tests; the full check runs once. Add the fewest tests that prove the change, none that wait on a timeout or the network.
- **Build first, test once (owner rule, 2026-11-28).** Write all the code of the batch first: many items, the whole brief if you can. No test, e2e or full-check between edits; waiting on them is the most annoying part of the work. When the batch is finished run **one** focused pass (the touched modules), then the full check once. Type checks and formatting at the end only. If an edit needs a fact, read the code instead of running a test.
- **Builds are incremental. Never `touch`, `cargo clean` or build `--release`.** Work in a loop of small checks:
  `scripts/heavy.sh cargo test --workspace --test it -- <subject>::` for the server, `cd web && pnpm test` for the console.
- **Choose the cheapest check that gives enough confidence** (see docs/process/workflow.md): documentation only needs no test; one small change
  needs its focused test; several related changes need focused tests and then `scripts/full-check.sh --quick` once, at the end (or
  `scripts/full-check.sh` when the brief says so). Paste `~/.cache/loamz/reports/<commit>.txt` whole. The browser test is `scripts/e2e-run.sh`:
  once, at the end, only when the brief says so; it starts and stops the stack for you.
- **Finish with a HANDOFF** (`tasks/HANDOFF.template.md`, saved as `notes/<name>-handoff.md`): what changed, decisions, limitations, what you did not test, risks.
- Commit subjects under 100 characters, no Co-Authored-By lines, no secrets, and never print `.dev/accounts.json` or passwords.
- Do not paste any output you did not just run. Say plainly what you did not do.

## Index (who starts with what)

Start a developer on a **track** (`tasks/track-<name>.md`, see [tracks](../docs/product/tracks.md)): it lists its work items in order, each a brief here. Prefixes: `ag-` console work, `cx-` server work, `cp-` review; the track owner does them all (suggested hands are in each brief).
Migration numbers are reserved per task (see each brief) so branches never collide; shared-file rules are in [parallel-work.md](../docs/process/parallel-work.md).
