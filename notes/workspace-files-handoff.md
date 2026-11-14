# Workspace Files Handoff

## Summary
Implemented the Workspace file browser, in-browser CodeMirror editor, runner and scheduler integrations, along with the Ingest wizard per `tasks/workspace-files.md`.

## Deliverables
1. **Workspace File Tree & Volume Picker (`web/src/components/WorkspaceTree.tsx`, `web/src/workspaceTreeUtils.ts`)**:
   - Volume picker via `<Select aria-label="Select Volume">`.
   - File tree with expandable folders, file type icons (`.py`, `.sql`, text).
   - Actions for New File, New Folder, FilePicker uploads, rename, and delete dialogs.
   - Pure tree utilities (`joinPath`, `parentPath`, `isCodeFile`, `fileLanguage`, `buildFileTree`) covered with unit tests in `web/src/units.test.ts`.

2. **Code Editor & Runner Panel (`web/src/components/WorkspaceEditor.tsx`)**:
   - Integrated CodeMirror 6 with dynamic language syntax highlighting (Python, SQL) and basic setup.
   - Dirty tracking and `Ctrl+S` / `Cmd+S` keyboard shortcuts.
   - Collapsible bottom Run output panel showing status badge, duration, stdout/stderr, output files, and link to full run details (`/runs/<id>`).

3. **Workspace Screen & File Execution (`web/src/screens/Workspace.tsx`)**:
   - Resizable/split two-pane layout (tree left, editor right).
   - Header with breadcrumbs, active file path, Save button with dirty indicator, Compute picker, "Run file" button, and "Schedule" button.
   - `.py` files submit job requests using `{ file: { volume, path }, inputs, reads, target }`.
   - `.sql` files submit SQL execution statements.
   - "Schedule" modal allows creating recurring jobs pointing to the file reference.

4. **Ingest Wizard (`web/src/components/IngestWizard.tsx`, `web/src/ingestUtils.ts`, `web/src/screens/Jobs.tsx`)**:
   - "Ingest data" button on the Jobs screen opening a 3-step wizard (Source, Target table, Mode & Cadence).
   - Supports Volume folder/file and URL sources with CSV/JSON/Parquet/NDJSON formats.
   - Mode support for Create, Append, and Replace.
   - Execution options: "Run now" (submitting volume import) and "Keep ingesting" (creating recurring schedule with `definition.kind === "ingest"`).
   - Ingest schedule summary rendering in the Jobs definitions table with folder/URL and target table.

5. **Navigation & Routes (`web/src/WorkspaceShell.tsx`, `web/src/route.ts`, `web/src/screens/WorkspaceOverview.tsx`)**:
   - Route `/` maps to Workspace Overview (`WorkspaceOverview.tsx`).
   - Route `/workspace` maps to Workspace Files (`Workspace.tsx`).
   - Sidebar item "Workspace" placed between Catalog and Jobs in `WorkspaceShell.tsx`.

6. **Documentation & Tests**:
   - Updated `docs-site/docs/console/workspace.md` and `docs-site/docs/console/jobs.md`.
   - Verified strict docs build: `cd docs-site && mkdocs build --strict` (0.46s, pass).
   - Added unit tests for path utilities, dirty state, and ingest helpers in `web/src/units.test.ts` (108 tests passing).
   - E2E Step 12 in `web/e2e/workflow.spec.mjs` verifying volume file creation, editing, dirty tracking, saving, compute execution, and output panel stdout.

## Verification
- **Unit & Type Tests**:
  - `web/pnpm exec tsc --noEmit`: 0 errors
  - `web/pnpm test`: 5 test files, 108 tests passed in 226ms
- **End-to-End Workflow**:
  - `scripts/e2e-run.sh`: ALL 12/12 steps passed (including Step 10 Jobs, Step 11 Shell, and Step 12 Workspace Files)
- **Full Quick Check**:
  - `./scripts/full-check.sh --quick`: PASS (fmt, clippy, test-sqlite 317 passed, test-postgres 265 passed, web 108 passed)
