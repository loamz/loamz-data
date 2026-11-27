# Antigravity: remove the stand-ins from track/data

Work in `~/personal/agent-framework/loamz-data-track-data`, branch `track/data`. No new worktrees. One cargo build at a time.

## Why
A lead review found that features reported as built are stand-ins. `CLAUDE.md` forbids stand-ins in the product.
- Ingestion: the scripts read `/egress/<name>.sock`, the sandbox mounts `/inputs/egress`. So a made-up `sample_record` row is written, and `replace` deletes the table's rows first.
- Connection test: always reports ok, with invented tables and rows.
- `POST /ingest` and a job's `egress` never check that the caller may use the connection.
- Kernels: the server invents Jupyter replies and the runner never starts Python.
- Console: `web/src/api.ts` returns mock data when a real route answers 404 or 501.

## Part 1 (do now): remove, do not repair
1. Connections, ingest and the egress door: server module, both `.py` scripts, `JobEgress`/`LeaseEgress`, `server/runner/src/egress.rs`, migration `0301`, routes, OpenAPI paths, tests, console and docs.
2. Kernels: server module, `server/runner/src/kernel.rs`, migration `0302`, routes, OpenAPI, tests, notebook kernel UI, `editor-extension/src/kernels.ts`, docs.
3. Console mocks: delete `web/src/mocks/*` and every `?mock=1` and 404/501 fallback. A failed call shows the error.
4. `docs/product/platform-map.md` and `notes/track-data-report.md`: mark connections, ingestion and kernels "not built".
Do not touch `server/server/src/work/alerts/` or `compute/pipelines/quality.rs` (Codex has them).

## Done means
`scripts/full-check.sh --quick` passes, and `git grep -in "mock\|sample_record" -- web/src server` shows only test files. Commit on `track/data`. Do not merge to main. Do not push.

## Part 2 (only after the lead approves part 1)
Rebuild ingestion for PostgreSQL only. It is done only when a test starts a real PostgreSQL, ingests its rows through the real runner sandbox, reads the same rows back from the Iceberg table, and shows that a person without permission on the connection gets 404. A failure must fail the run and write nothing.

## Report
Say what you ran and its output. List everything you did not verify. Never report a stub as built.
