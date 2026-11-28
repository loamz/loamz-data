# Console Shell & Navigation

The Loamz Data console provides an organized, high-density environment designed for data engineering and AI/ML workflows, modeled after modern cloud lakehouse interfaces.

---

## Sidebar Structure

The primary sidebar organizes workspace tools into focused, small-caps sections:

- **Top Navigation**:
  - **Home**: Workspace overview and recent activity.
  - **Catalog**: Unified Unity/Iceberg Catalog explorer for catalogs, schemas, tables, and volumes.
- **BI**:
  - **SQL editor**: Superset SQL Lab inside the console, with multi-tab queries, catalog/schema browser, saved queries, query history, and a compute picker in its toolbar.
  - **Dashboards**: Superset dashboards and charts for the workspace.
- **DATA ENGINEERING**:
  - **Jobs**: Definitions and schedules for repeatable workloads with plain-English cron triggers.
  - **Runs**: Flat workspace execution history across all scheduled and ad-hoc jobs.
  - **Alerts**: Scheduled SQL condition checks and notifications.
- **MODELS** (core ML, the things that are models):
  - **MLflow**: experiments, runs, registered models, prompts, traces and evaluation, for classic ML and for LLM apps.
  - **Serving**: registered models behind HTTPS endpoints that start on demand.
  - **Features**: the feature store.
  - **Playground**: MLflow's own Playground, opened in one of your experiments (chat with an endpoint you may use, load and save prompts). It needs an experiment: create one in a schema of the Catalog first. Who may use which endpoint and the budgets are the AI Gateway's.
  - **AI Gateway**: govern access to LLM endpoints (keys, budgets, usage); members see their own usage.
- **AGENTS** (the wiring around models):
  - **Agents**: the agents of this workspace, their tools, triggers and runs (shown when a Loamz Agents server is connected).
  - **Knowledge**: knowledge bases built from volumes and tables, with the caller's own access applied on every search.
- **Compute**:
  - **Compute & Runners**: Attached execution clusters, worker nodes, and sandbox configuration.
- **Footer**:
  - **Settings**: Workspace administration (Members, Service Principals, Storage, Entitlements).

### Collapsible Sidebar

The sidebar can be collapsed to icon-only mode using the toggle button on its outer edge or persisted via user settings. When collapsed, navigation icons remain fully interactive with hover tooltips.

---

## "New" Menu

Located at the very top of the sidebar, the **+ New** button provides quick shortcuts to create workspace resources:

- **SQL query**: Opens a blank query tab and navigates immediately to the SQL editor.
- **Job**: Launches the New Job modal to configure an ad-hoc or scheduled script/SQL job.
- **Ingest**: Opens the file import wizard to ingest data from web addresses (HTTPS) or attached storage volumes.
- **Table**: Opens the import dialog configured for table creation from structured files.

---

## Global Search (`Ctrl+P` / `⌘P`)

Centered in the top bar, Global Search allows rapid keyboard-driven navigation across the workspace:

- **Shortcut**: Press <kbd>Ctrl</kbd>+<kbd>P</kbd> (or <kbd>⌘</kbd>+<kbd>P</kbd> on macOS) anywhere in the application.
- **Grouped Results**: Matches are categorized by kind: Tables, Views, Volumes, Jobs & Pipelines, Experiments, Models, Prompts, and Functions.
- **Keyboard Navigation**: Use <kbd>↑</kbd> and <kbd>↓</kbd> arrows to cycle through results; press <kbd>Enter</kbd> to open the selected item immediately (or the first result if none is selected). Press <kbd>Esc</kbd> to dismiss.
- **Empty State**: Displays plain helpful words directing the user to search tables, queries, jobs, and models.

---

## The List Pattern

Object listings (Jobs, Experiments, Models, Prompts, Functions) share a consistent, high-density layout:

- **Search & Filters**: Real-time name search, Owner filter (`All` vs `Owned by me`), and Type or Time-window filters.
- **Sortable Columns**: Sort by Name (A–Z / Z–A), Owner, or Created/Modified timestamp.
- **Principal Component**: Displays identity badges (person, service principal, or group) with names and icons rather than raw IDs.
- **Density**: 32–36px row spacing keeping data compact and scan-friendly.
- **Pagination**: 50 items per page with clear `Previous` and `Next` controls.
