# Knowledge: a real index, end to end (branch task/lead-knowledge-index)

Read `tasks/README.md`, `AGENTS.md`, `docs/proposals/0018-knowledge-bases.md`, `notes/lead-knowledge-real-handoff.md`. Server, sandbox job, console. Test rule: 2 minutes.

## Why
Embeddings and the page are real, but no index has ever completed on a real machine: the job imported Agents code that the sandbox lacks. That is fixed
on main (`index_job.py` now has its own stdlib reader for Markdown, HTML and text and names the files it leaves out). Nobody has run it yet.

## Do
1. **Prove it for real:** your own server (fresh database, free port, see `scripts/e2e-run.sh`), a real runner in gVisor, a real MLflow gateway with an
   embedding endpoint (a tiny OpenAI-compatible server in the test only, as the knowledge tests do), a volume with a few Markdown and HTML files:
   create the knowledge base, index, see state `ready` with documents and chunks, search with each strategy, and see bob (no source grant) get nothing.
   Write it as `scripts/knowledge-smoke.py`; fix whatever breaks. Report the output.
2. **PDF and Word:** the job leaves them out today. Read them with open source that fits the sandbox image (pypdf, python-docx or similar: pure
   Python, added to `server/runner/rootfs/Dockerfile`, versions pinned, noted in `docs/ops/`), bounded (pages, bytes, time) because files are untrusted.
   Say in `last_run` which files were left out, so a person is never told "ready" while half their folder is missing.
3. **Layering:** `compute::knowledge` calls `ai::gateway::call`, which is a service after it in the line. Invert it: a small trait in `kernel` (or the
   model) that the gateway implements and `App` holds, so knowledge names no gateway code. `layering.rs` must still pass, and should now also fail for
   this kind of upward use if it can do so simply.
4. **Refresh:** `refresh: {mode: "manual"}` is the only mode. Add `on_change`: a scheduled check that re-indexes when a source's files changed (content
   hash, as the index already keeps), as the owner, capped per hour. Console: a refresh choice in the create dialog and the detail.
5. Docs and spec updated; `gen_api.py` regenerated.

## Done means
Focused tests on SQLite and Postgres, layering, clippy, `pnpm exec tsc --noEmit`, `pnpm test`; the smoke output in
`notes/lead-knowledge-index-handoff.md` with what you could not run. Commit with short subjects, no trailers; do not push or merge; do not touch the
dev stack on 8020, 5180, 8097, 5100, 8095.
