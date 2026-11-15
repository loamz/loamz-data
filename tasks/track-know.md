# Track T-KNOW: Knowledge bases (RAG)

Start with one line: `Do tasks/track-know.md.` You are the developer of this whole area: server, console, doors and runner pieces it needs, SDK, deploy, docs. Standing rules: `tasks/README.md`, `docs/process/parallel-work.md`, `docs/process/integrating-a-tool.md`, `docs/product/tracks.md`.

## Reference implementations (read before you write)
Read `docs/process/reference-implementations.md`: it says which file to copy for each step. For this track: Pipelines section (kind edits, definition table, `submit_step`-style jobs run as the person) and `compute/import_job.py` for a server-written job script.

## Mission
People turn folders and tables into knowledge that agents and humans search with the right strategy, and never see what they may not read.

## Contracts (final; change them by committing to the proposal first)
0018 (knowledge bases)

## You own
server `compute/knowledge/` (+ `index_job.py`), kind `knowledge_base` in `catalogs/model.rs` and `kernel/authz.rs`; console `screens/knowledge/`, `components/knowledge/`; the retrieval library contract with `../loamz-agents` (a short interface note, no code import).

## Work items, in order
Each item that names a brief (`tasks/<name>.md`) is that brief; do not wait for another track, build to the contract with fakes and mocks.
1. `cx-knowledge`: kind, indexing job (chunks, outline, graph tables), `/search` with grant filtering, `/outline` and `/section`.
2. `ag-knowledge-pages`.
3. Strategy plug-in contract with Agents (which package the job installs, how "auto" picks) and an evaluation set: 20 questions over a sample folder with expected sources, run as an MLflow evaluation.
4. Later: more sources (web pages, mailbox attachments via Agents connectors) and refresh schedules.

## For Copilot

Work in small steps: take one work item at a time (each brief is self-contained), commit it, write its hand-off, then take the next. Do not start a work item you cannot finish in the current request; leave `notes/<item>-todo.md` accurate so the next request resumes exactly there.

## Interfaces
- You need: `T-AI` for embedding and extraction endpoints (the fake endpoint is enough until then).
- You give: `knowledge_search` and `knowledge_outline` tools to `T-AI`'s MCP server.

## Working rhythm
One worktree and branch per work item (`task/<name>`), keep `notes/<name>-todo.md`, hand-off `notes/<name>-handoff.md` at the end of each item. Security-sensitive items are marked: ask the lead to review before merge, do not wait idle (start the next item).
When your branch is ready the lead integrates it with `scripts/integrate.sh task/<name>`.

## Track done when
Every work item is integrated, the track's browser step is in `web/e2e/workflow.spec.mjs`, its docs-site page and platform-map row say "built", and a short `notes/track-know-report.md` lists what is not done and why.
