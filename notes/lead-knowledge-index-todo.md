# Todo: lead-knowledge-index

- [x] 3 Layering: `kernel::models::Models` trait, `App.models`, gateway implements it, knowledge names no gateway code; layering test fails for upward use
- [x] 2 PDF and Word read in the sandbox (pypdf, python-docx), bounded; Dockerfile pinned; docs/ops note; left-out files in `last_run`
- [x] 4 Refresh `on_change`: scheduled check as the owner, capped per hour; console choice in create dialog and detail
- [x] 1 `scripts/knowledge-smoke.py`: real server, runner in gVisor, real MLflow gateway, volume with md/html/pdf/docx, search each strategy, bob gets nothing
- [x] 5 Docs, spec, `gen_api.py` regenerated
- [x] Focused tests (sqlite + postgres), layering, clippy, `pnpm exec tsc --noEmit`, `pnpm test`
- [x] Handoff `notes/lead-knowledge-index-handoff.md` with smoke output and what could not run
