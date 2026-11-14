# Workspace Files & Code Runner

The Workspace console (`/workspace`) provides a unified development environment for data engineers to author, test, and schedule code files directly against volumes in Loamz Data.

---

## Overview

Inspired by the Databricks Workspace layout, the console combines a two-pane layout:
- **Left Pane (Volume File Tree)**: Select a managed volume, explore directories, create, upload, rename, and manage files.
- **Right Pane (Code Editor & Output Runner)**: An integrated CodeMirror editor supporting Python and SQL syntax highlighting, live dirty-state tracking, immediate code execution on chosen compute targets, and recurring job scheduling.

---

## File Storage & Volume Integration

Workspace files live directly within Loamz Data volumes (`/workspaces/{ws}/volumes/{id}/files/{path}`):
- **Directories**: Represented as path prefixes (e.g. `etl/daily/pipeline.py`), requiring no artificial storage hierarchies.
- **Volume Picker**: Dropdown selector allowing engineers to switch between volumes available within the workspace.
- **Tree Management**:
  - **New File**: Create empty `.py`, `.sql`, or text files at the current folder level.
  - **New Folder**: Create nested directory paths.
  - **Upload**: Upload local datasets or script files directly into any volume folder.
  - **Rename / Move**: Rename files seamlessly (executed as copy + delete).
  - **Delete**: Safe file deletion protected by confirmation prompts.

---

## Code Editor & Runner

The right pane features an integrated code editing environment:

### Syntax Highlighting & Editing
- **Python (`.py`)**: CodeMirror language package with syntax coloring for Python scripts.
- **SQL (`.sql`)**: PostgreSQL dialect highlighting for queries and data transformations.
- **Save (`Ctrl+S` / `⌘S`)**: Instant file persistence with visual dirty-state tracking (disabled Save button when unchanged, active indicator dot when edited).

### Compute Selection & Execution ("Run file")
- **Compute Picker**: Select which machine or serverless compute runner executes the code.
- **Execution Path**:
  - **Python files**: Dispatches `POST /workspaces/{ws}/runs` referencing the file in the volume (`file: { volume: <id>, path: "<path>" }`) with the volume mounted as an input read.
  - **SQL files**: Executes query statements directly through the workspace statement engine with tabular output.
- **Collapsible Output Panel**:
  - **Output Tab**: Live stdout and tabular execution results via `<ResultGrid>`.
  - **Logs Tab**: Standard error and runtime execution traces.
  - **Status & Duration**: Real-time elapsed duration timer and run status badge (`running`, `succeeded`, `failed`).
  - **Direct Link**: Quick access to open the full execution page at `/runs/<id>`.

---

## Scheduling by Reference

Data engineers can schedule Python files to run periodically without copy-pasting code into schedule bodies:
- Clicking **Schedule** opens the cadence configuration modal.
- Creates a schedule definition referencing the underlying file (`job: { file: { volume: <id>, path: "<path>" } }`).
- Because execution reads the file directly on each trigger firing as its owner, subsequent edits to the volume file automatically take effect on the next scheduled run.
