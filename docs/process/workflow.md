# How we develop: one workflow for the lead and the agents

The goal is the most useful engineering work per unit of compute and per minute of the owner's time, not the most tests or commands run.
Measured on this code: a real edit rebuilds in 3 to 5 seconds once a worktree is warm, and the server's whole test suite runs in about 15 seconds.
What was slow was process, so the process is what this page fixes.

## Lanes and owners
- **The console shell** (sidebar, global search, the list pattern, the New menu) has one owner, Antigravity (`tasks/console-shell.md`), and it goes first, so lanes A and B only add
  screens inside it. Lane B's screens live under `web/src/screens/ai/`.
- **Lane A, data engineering workspace** (files, environments, ingestion, scheduling, pipelines): Antigravity builds the console side (`tasks/workspace-files.md`);
  the lead adds the server pieces it needs (a job or schedule that reads a file, an ingest schedule); Airflow pipelines (`tasks/workflows-airflow.md`) later.
- **Lane B, the AI/ML pane** (MLflow: experiments, runs, traces, evals, prompts, models, agents): Copilot builds the screens and the gates
  (`tasks/console-mlflow.md`, then `tasks/beta-gates.md`); the lead builds the backend that is missing (OTLP traces, evaluation runs).
- **Lane C, core, governance, interop, the website and console shell, integration:** the lead. Codex takes self-contained backend work with a checklist
  when it is running (now: `tasks/functions-finish.md`).
Two people never edit the same directory in one wave.

## A wave
1. The lead writes up to three goals as briefs in `tasks/`. An agent is started with one line: `Do tasks/<name>.md.`
2. Each agent works alone in its own worktree and branch, for hours, not days. It starts with `git merge main`.
3. **No merges during a wave.** At the end the lead integrates, one branch at a time, with `scripts/integrate.sh task/<name>`, and runs the full
   check once. Then the worktrees are deleted.

## The cheapest check that gives enough confidence
Pick the cheapest row that covers the change, and say in the hand-off why you ran what you ran. Nothing is re-run because someone else might have.

| The change | What to run | Budget |
|---|---|---|
| Documentation only | nothing | - |
| Typing, an editor save | `cargo check` / `tsc` (the editor does it) | under 5 s |
| One small isolated change | the focused test: `scripts/heavy.sh cargo test --workspace --test it -- <subject>::` or `pnpm test` | under 20 s |
| Several related changes | focused tests, then `make quick` once, at hand-off | under 2 min |
| Cross-cutting, security or integration | `make quick`; the lead then runs `make full` once after integrating | under 5 min |
| A browser screen | `scripts/e2e-run.sh`, once, at the end | a few minutes |

`make quick` = format, Clippy, tests on SQLite and PostgreSQL, web. `make full` adds the SQL worker and the end-to-end smoke on the debug
binaries. Both write a report to `~/.cache/loamz/reports/<commit>.txt`.

## One machine, one budget
- Everything heavy runs through `scripts/heavy.sh` (one lock; it says who holds it). The browser test, `scripts/e2e-run.sh`, takes the same lock and always
  stops what it started. A command that starts servers does not keep the lock.
- Builds are incremental. Never `touch`, `cargo clean` or build `--release` "to be sure": it throws the cache away and costs minutes of every core.
- No fixed ports in tests or the smoke: each run picks free ports. The one exception is the web app of the browser test (Keycloak knows
  `localhost:5180`), which is why only one browser test runs at a time.
- The browser test is hermetic: `scripts/e2e-run.sh` works from any worktree (it needs the dev containers and `deploy/dev/seed.py` run once, and
  `loamz-worker` built once in the main checkout). It makes its own server, database, MLflow and runner in a per-run folder, seeds them through the
  API (`scripts/e2e-seed.py`: workspace Main, `nyc.main.trips`, one compute), runs `web/e2e/workflow.spec.mjs` (about 1 minute) and removes everything.
  It stops itself after 5 minutes so it can never hold the lock for long. `KEEP_RUN=1` keeps the run folder with its logs.
- One worktree per task; close the others in the editor.

## Done means
The report file from `scripts/full-check.sh` pasted whole, and a `HANDOFF` note (`tasks/HANDOFF.template.md`): what changed, the decisions taken and why,
known limitations, scenarios not tested, risks introduced, and which checks ran and why. A green report does not prove the design is right.
Nothing else counts as a claim; output that was not just run is rejected.

## Tests
- **A flaky test is a bug.** `scripts/flaky.sh <subject> [runs]` repeats a subject in parallel; a failure there is fixed or left failing with a finding.
  Never retry until green. (It found a real double-firing race in the scheduler.)
- **Test time is a visibility rule.** A test over 2 s needs a one-line reason in a comment; `scripts/slowest.sh` lists the slowest ten.
- Test databases are copies of a prepared template, so a test does not migrate a database each time.

### Timing tests

`scripts/full-check.sh --quick` builds the Rust test binaries separately, then gives the SQLite and PostgreSQL runs 120 seconds each. The second run selects the opt-in integration cases, including PostgreSQL, because the SQLite cases already ran. The stage time includes time waiting for the shared lock. The Rust summary also reports time inside the completed suites. A failing Rust stage lists the ten slowest finished tests and names tests still running when the log ended.

Run `scripts/full-check.sh --quick` and `scripts/slowest.sh` directly. They acquire the shared lock for their own commands. The timing reports use the existing libtest processes and enable libtest's JSON timing output on the pinned Rust toolchain. Those processes share the test keys and database template setup. See [nextest's process model](https://www.nexte.st/docs/design/why-process-per-test/).
