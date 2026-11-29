# Finish the product, Codex's part 2 (2026-11-29)

Work in `loamz-agents`, a new worktree from `main` (`../loamz-agents-authority`, branch `task/cx-authority`). `main` has your earlier work merged.
Same rules as `cx-finish.md`: never edit `loamz-data`, never start or stop a running service, never call a real model, commit each task when done,
build a whole task then test once, `make check` must pass, write `notes/cx-finish-2.md`. No deployment work: the owner has put it aside.

## 1. A run keeps its authority across a restart (your own finding)
`RunAuths` holds a run's authority in memory, so after a restart (or on another worker) a workflow that waited for an approval cannot continue.
Rules that stay: a person's token is never written anywhere, and work no person is present for uses a sealed service principal.

- Runs with a sealed principal (a workflow's or an automation's): the host supplies it again when any worker resumes the run (a resolver the
  runtime asks when it has no authority for a run). Nothing new is stored: it is opened from the row that already holds it.
- Runs on a person's own authority: when the owner or the run's starter acts on the run (approves, rejects, or a new "resume" call), their fresh
  token is attached again before the run continues. An approver who is not the owner never lends their authority.
- A step that finds no authority must not say "Pipeline not found" or fail silently: the run waits, with a reason the API shows
  (`needs_owner`), and the owner can resume it. Say how it appears in the OpenAPI spec so the console can draw a Resume button.
- Tests: restart (new runtime on the same store) between approval and the next step, for both kinds; a stranger gets 404 on resume.

## 2. Agents send their traces to the workspace's MLflow
The roadmap's "Loamz Agents connected (traces, prompts, evaluations)": today Agents sends nothing. Read how Data serves traces
(`../loamz-data/specs/data/v1/openapi.yaml`, `docs/design` about MLflow and OpenTelemetry; read only).

- A chat turn and an agent step of a workflow export their spans (model calls, tool calls, token counts) to the workspace of the agent, through
  Data's public API, as the run's own authority. No content is sent unless a setting turns it on. Failure to export never fails the run.
- Off by default behind a setting; tests with a fake Data. Say plainly what a workspace admin must grant for it to work.

## Done means
`make check` passes, the note says what was run and what was not verified.
