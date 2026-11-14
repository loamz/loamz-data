# workspace-files todo

- [x] Pure mapping utilities and unit tests (path joins, tree building from flat file paths, dirty state tracking)
- [x] Workspace left pane: Volume picker and file tree (create folder via path, create file, rename via copy+delete, delete, upload)
- [x] Workspace right pane: CodeMirror editor with Python and SQL highlighting, Save (Ctrl+S), dirty indicator, and Run panel below editor
- [x] File execution and scheduling: "Run file" on .py submits job with file ref, on .sql submits statement; "Schedule" creates schedule with file ref
- [x] Ingest wizard on Jobs screen: Ingest button beside New job, Run now via /imports, and "Keep ingesting" schedule with ingest definition
- [x] Display ingest schedules in Jobs list with folder and target
- [x] Sidebar item "Workspace" between Catalog and Jobs in WorkspaceShell and route in route.ts
- [x] Update docs-site/docs/console
- [x] Unit tests passing via vitest and tsc --noEmit
- [x] Run scripts/e2e-run.sh ONCE at the end with workflow step (create file, save, run, see output)
- [x] Run scripts/full-check.sh --quick and verify PASS
- [x] Write notes/workspace-files-handoff.md
