# Data engineering workspace in the console (branch task/workspace-files)

Lane A: the place where a data engineer keeps code, runs it and schedules it, like Databricks' Workspace. Console work on APIs that exist today.
Do NOT change the server or OpenAPI; list any missing API as a gap. Decisions are final:
- **Where files live:** in volumes. A workspace file is a file in a volume (`GET/PUT/DELETE /workspaces/{ws}/volumes/{id}/files/{path}`); folders are path
  prefixes. No new storage.
- **Sidebar:** a new item "Workspace" (between Catalog and Jobs). Left pane: a volume picker and the file tree of that volume (create folder via a
  path, create file, rename = copy + delete, delete, upload). Right pane: an editor with Python and SQL highlighting (CodeMirror is already a dependency,
  see the SQL editor), Save (Ctrl+S) writes the file, and a dirty marker.
- **Run:** "Run file" on a `.py` file submits a job (`POST /workspaces/{ws}/runs`, `script` = the file content, with the volume it came from as an input read;
  see `web/src/screens/Jobs.tsx` and `docs/design/compute.md` for the job fields) on the compute the person picks (the same picker as the SQL editor).
  On a `.sql` file it submits the statement through the SQL path. Output, logs and files appear in a panel below the editor, and a link opens the Run page.
- **Create job from file:** from a file, "Schedule" opens the existing New job dialog prefilled with the script text and a note that it is a copy
  (the server will later reference files; do not invent that now).
- **Ingest wizard:** on the Jobs screen, "Ingest" (a button beside New job): pick a source (a volume folder or file, or an https address), a target
  `catalog.schema.table`, a mode (create, append, replace), and run it now through the existing `POST /workspaces/{ws}/imports`. A later brief adds
  scheduling it.
- Calm screens, shared design system only, plain words, the Principal component for every person shown, no page subtitles.
Unit tests for every mapping function (path joins, tree building, dirty state). Update docs-site/docs/console. Run `scripts/e2e-run.sh` ONCE at the end with a
step that creates a file, saves it, runs it and sees its output.
