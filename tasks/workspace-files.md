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
- **Schedule a file:** the server now runs a file by reference. From a `.py` file, "Schedule" creates a schedule (`POST /workspaces/{ws}/schedules`) whose job is
  `{"file": {"volume": <id>, "path": "<path>"}}` (no script text): the file is read each time it fires, as its owner, so editing the file changes what runs.
  `POST /workspaces/{ws}/runs` takes the same `file` for "Run file"; use it instead of sending the content.
- **Ingest wizard:** on the Jobs screen, "Ingest" (a button beside New job): pick a source (a volume folder or file, or an https address), a target
  `catalog.schema.table`, a mode (create, append, replace), and run it now through the existing `POST /workspaces/{ws}/imports`. A second option, "Keep ingesting", creates a schedule whose definition is
  `{"ingest": {"volume", "folder", "format": "csv"|"parquet", "target", "max_files"}}`: each new file of the folder is taken up once (the first creates
  the table, the rest append). GET /schedules returns `definition.kind` = "ingest" for these; show them in Jobs with the folder and target.
- Calm screens, shared design system only, plain words, the Principal component for every person shown, no page subtitles.
Unit tests for every mapping function (path joins, tree building, dirty state). Update docs-site/docs/console. Run `scripts/e2e-run.sh` ONCE at the end with a
step that creates a file, saves it, runs it and sees its output.
