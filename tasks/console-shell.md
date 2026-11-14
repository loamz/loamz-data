# The console shell at Databricks level (branch task/console-shell)

You own the console's structure: sidebar, global search, "New" menu, and the list pattern every object page uses. Other people add screens
INSIDE it later (lane B adds its screens under `web/src/screens/ai/`), so finish this first and keep it small. Console only: do NOT change the
server or OpenAPI; list a missing API as a gap. Use the shared design system only (web/src/design is read-only, rules in web/src/design/DESIGN.md);
keep screens calm and compare against the reference before adding anything: one control where the reference has one. Decisions are final:
1. **Sidebar** in sections, as Databricks groups them. Top: Home, Workspace, Catalog. "SQL": SQL editor, Queries, Query history. "Data engineering": Jobs,
   Runs. "AI/ML": Experiments, Models, Prompts, Functions. Then Compute. Bottom: Settings. Only items whose screen exists today; do NOT add disabled or
   "coming soon" items. Section labels are small caps like the reference. Collapsible to icons, remembering the choice.
   - Workspace is a placeholder route only if `tasks/workspace-files.md` is not built yet: leave it out until that task lands (it adds the item and the screen).
   - Experiments, Models, Prompts and Functions each open a LIST page of that kind across the workspace's catalogs (use `GET /workspaces/{ws}/search` with the
     kind filter, see specs/data/v1/openapi.yaml), each row linking to its existing object page in the catalog.
2. **The list pattern** (one component, used by those four lists, Jobs and Queries): a search box, filter chips (Type, Owner, Last modified/Created),
   sortable columns, a Name link, Owner as a Principal, a created or modified time, and a row menu. Look at the Databricks Workspace list in
   docs/design/reference/databricks-workspace.png (the owner's screenshot) for density and spacing. Pages of 50 with Previous/Next.
3. **Global search** (Ctrl+P and a box in the top bar, centered): searches catalog objects (the search API), saved queries and jobs by name; results grouped by kind;
   Enter opens the first. Plain words in the empty state.
4. **"New" menu** (top of the sidebar, like Databricks): SQL query, Job, Ingest, Table (import a file). Each opens the screen or dialog that already exists.
5. **Workspace settings Members screen**: show people by name (the Principal component), never a raw id; add a person by email or name (use the directory lookup
   the account screen already uses), not by "Keycloak user id".
6. Breadcrumbs and the page header follow one shape everywhere (title, one line of context if needed, actions at the right).
Unit tests for the grouping, filtering and sorting functions; update docs-site/docs/console; run `scripts/e2e-run.sh` ONCE at the end with a step that uses
the new sidebar, global search and one list page.
