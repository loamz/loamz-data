# Reference implementations: how the editor, MLflow and Airflow were built

When you add a feature, copy a pattern that already works instead of inventing one. Three things in this repo were built end to end with the same recipe
([integrating-a-tool.md](integrating-a-tool.md)); this page says, for each step of the recipe, **which file to open, what to copy and what not to copy**.
`git show <commit>` for the commit named in each section shows the whole change as it landed (the file list is the checklist for the same kind of work).

| Reference | What it shows | Read it for | Commits |
|---|---|---|---|
| **Pipelines (Airflow)** | a new catalog kind with a definition, a tool behind a door, steps that call back as the owner | any tool with "things" in it (serving, features, knowledge bases, dashboards, alerts) | `01cfaf1e` (kind, definition, file, steps), `c2fec0f9` (door, console, e2e), `81936b35` (spike) |
| **MLflow** | a tool with its own access control, framed UI, grants synced from the catalog, per-person data rules | any tool with its own users and permissions (Superset, the AI gateway) | `5b097810` and `417a797e` (native mode), `c290088d` (own origin), `268029cb` (first door) |
| **Workspace editor** | a per-person process behind a door, tokens that stand for the person, idle stop, git and MLflow sign-in from inside | long-running per-person or per-endpoint processes (kernels, serving, apps) | `7d07c37a`, `35221aa6`, `335f7794`, `496df4fb` |

## 1. Pipelines (Airflow): the pattern for a new catalog kind

**A kind is a few small edits plus one module.** The file list of `git show --stat 01cfaf1e` is the checklist:
- `governance/catalogs/model.rs`: the `Kind` variant, `as_str`, `parse`, `parent()`. `governance/catalogs/service.rs`: the `CreateX` privilege in the `match`, the folder `match`. `governance/catalogs/api.rs`: the branch that takes a `definition` on `POST /securables` and calls your service.
- `kernel/authz.rs`: the privilege (`CreatePipeline`), its name `CREATE_PIPELINE`, the `ALL` array length, the roles that carry it.
- `governance/lifecycle/service.rs` (`remove_subtree`): what to do when it is dropped (here: take the file away first). Erase goes through the same function.
- The module `compute/pipelines/`: `model.rs` (pure: the definition, its limits, `validate`, the Airflow file; unit tests inside), `store.rs` (SQL only), `service.rs` (`create` through `catalogs::create_with` so the catalog row, your definition row and the audit entry are one transaction; `get`/`update` with `iam::require`; `access()` for the list of what a person may see/run/change), `api.rs` (routes, thin), `door.rs` (the framed tool).
- `migrations/0001_init.sql`: the definition table (`pipeline_defs`, cascade on the securable), and the table for per-call state (`pipeline_step_runs`, keyed so a repeated request returns the same run).
- `server/tests/it/pipelines.rs`: the shape of a feature's tests (the `both!` macro runs each on SQLite and PostgreSQL; fakes for the vault, a fake runner).
- `specs/data/v1/openapi.yaml`: every route (the `the_routes_and_the_spec_agree` test fails otherwise). `tests/layering.rs`: the service order list.
- Console: `kinds.ts` (icon, label, group), `api.ts` (types and calls), `screens/Catalog.tsx` (the tab and the **New** dialog for this kind), `components/PipelineEditor.tsx` (a definition editor; copy its structure for any definition).

**Steps that call back as the owner** (copy for serving calls, knowledge indexing, ingest, feature materialization): `compute/pipelines/service.rs::dispatch` re-reads the owner's rights now (`owner_context`, `workspaces::open`, `orgs::sides`, `iam::require`) and calls the same `compute::submit_sql/submit_job/submit_import` paths a person's own request takes. `compute/pipelines/api.rs::Operator` is a bearer key kept in OpenBao that can ask for a step and read a step's state and nothing else (constant-time compare).
The operator in the tool: `deploy/airflow/loamz_airflow/operators.py` (one call, a poll, the key from the environment).

**The tool's own sign-in plug-in:** `deploy/airflow/loamz_airflow/auth_manager.py` (small: one real decision, everything else refused). Its spike: `scripts/airflow-spike.sh` + `scripts/airflow_spike.py` (two people, two teams, proves what each can and cannot see; a spike is the first file of any new tool).

**Dev and e2e wiring:** `scripts/lib-airflow.sh` (start the tool hermetically with its keys), the block in `scripts/dev.sh` and in `scripts/e2e-run.sh` (secret into OpenBao, settings as environment), the browser step 14 in `web/e2e/workflow.spec.mjs`.
**Deploy:** `../loamz-deploy/roles/airflow/` (user, loopback-only unit, own database, keys, a loopback check), Caddy route, the data role's settings, `docs/ops/airflow.md`.
**Docs:** `docs/proposals/0014-airflow-in-the-console.md` (the proposal grows a "Spike result" and a "Built" section), `docs-site/docs/console/pipelines.md`.

## 2. MLflow: the pattern for a tool with its own access control and a framed UI

Read `docs/proposals/0013-mlflow-native-auth.md` first (study, spike, built), then:
- **Identity in:** `deploy/mlflow/loamz_auth.py` (an `authorization_function`: verifies a header `person|seconds|hmac` signed with a key only the door and the tool know; creates the user on sight with no rights). `ai/mlflow/native.rs::identity_header` signs it; `as_service` sends the service identity.
- **Grants out, synced from the catalog:** `ai/mlflow/native.rs::sync_person` (one role per person and workspace, one grant per object at the level the catalog implies, removed when no longer held; run when the person opens the tool, every five minutes and after creating something), `follow_admin` (workspace admins hold the tool's admin role), `ensure_workspace`.
- **Per-person data rules the tool cannot do** stay ours: traces are private to their maker, so trace routes go through the gateway code (`ai/mlflow/traces.rs`, `guard.rs` for what may be stored); copy the idea (keep an owner column, filter on it) when a tool's own model is coarser than ours.
- **The framed UI, safely:** `ai/mlflow/door.rs` (ticket, cookie, pass list, bridge script for theme/address/renewal, hiding ungoverned menu items, dark-mode fix-up) and `governance/workspaces/ui_session.rs` + `store.rs` (tickets live a minute and work once; sessions twelve hours; trimmed to five per person; ended on sign-out, unassignment, erase). Console: `screens/MlflowView.tsx`, `site.ts` (`mlflowOrigin`), `auth.ts` (sign-out ends sessions), `vite.config.ts` proxy.
- **Pass-through vs checks:** `ai/mlflow/ui.rs` (the earlier allow-list approach that proved too small: do not repeat it; `native::pass` is the approach that replaced it), `registry.rs` and `service.rs` (catalog objects named `catalog.schema.name` mapped to the tool's names: copy when a tool's names must be unique per workspace).
- **Tests:** `tests/it/mlflow.rs` and `mlflow_native.rs` use a fake MLflow server (read `common/mod.rs::server_with_native_mlflow`); `scripts/lib-mlflow.sh`, `scripts/gateway-spike.sh` show the real tool started hermetically.
- **Deploy:** `../loamz-deploy/roles/mlflow/` (loopback, own databases, the plug-in copied in, the door key).

## 3. Workspace editor: the pattern for a long-running process per person

Read `docs/proposals/0010-workspace-and-git.md`, then:
- **Two secrets, hashed at rest:** a cookie for the browser and a token (`et_...`) for the process itself, standing for the person in one workspace: `governance/workspaces/editor.rs` (the model and rules, pure), `store.rs` (tables), `ide.rs` (the routes: open, stop, the proxy's sign-in check), `service.rs::open`. A token never carries more than the person's rights in that workspace (`Identity::is_editor()` restrictions are in `kernel/auth.rs` and `governance/context.rs`).
- **The host that runs the process:** `kernel/editors.rs` (`EditorHost` trait: `DockerCli` for the beta, a production manager later; `sweep_forever` stops idle ones by counting connections in `/proc/net/tcp`). Serving and kernels follow the same shape: a trait for "where it runs", an idle sweep, a per-person or per-endpoint record.
- **The image and what is baked in:** `deploy/ide/` (`Dockerfile`, `start.sh`, `identity.sh`, `defaults.json`, the git credential helper under `sdk/src/loamz/git_credential.py`, the extension in `editor-extension/`). Settings applied by configuration, never overlays.
- **Credentials the process may use without holding them:** `governance/workspaces/git_credentials.rs` (vault-kept, handed to the process only when asked, audited), `compute/secrets.rs` (secrets for jobs, scrubbed in the runner at `server/runner/src/spec.rs`).
- **Console:** `screens/Workspace.tsx` (one tab bar: files and editor windows, the Open-folder dialog, windows remembered), `screens/GitAccess.tsx`.
- **Runner doors (for sandboxes with no network):** `server/runner/src/door.rs` (the catalog door and the storage door: a Unix socket that forwards only what the run declared). An egress door follows the same pattern.

## What not to copy

- Hand-mapping a tool's REST routes one by one (`ai/mlflow/ui.rs` at the start): it never keeps up. Use the tool's own plug-in point for access, and a pass list at the door.
- Authorizing from the environment or giving a tool a service identity that can do more than the person: always the person's rights, now.
- A tool's own UI deciding what governance must decide (creating objects, grants, secrets): creation and definitions are ours; the frame shows and operates.
- Editing `0001_init.sql` in a task branch (use your own numbered migration file; see parallel-work.md).

## Quick map by what you are building

| You are building | Start from |
|---|---|
| a catalog object with a definition (endpoint, feature view, knowledge base, alert) | Pipelines section 1: kind edits, module layout, tests |
| a framed open-source UI (Superset, a model UI) | MLflow door + Airflow door (the shared door, once extracted) and `AirflowView.tsx` |
| a tool's sign-in plug-in | `loamz_auth.py` (header) or `auth_manager.py` (token) and a spike script |
| a long-running process per person or endpoint (serving, kernels, apps) | the editor: `EditorHost`, idle sweep, token that stands for the person; plus the relay in 0017/0020 |
| a job the server writes and runs as the person | `compute/import_job.py`, `maintenance_job.py`, `pipelines/service.rs::submit_step` |
| per-person data inside a shared store | `ai/mlflow/traces.rs` (owner column and filtered search) |
| a framed page in the console | `MlflowView.tsx` / `AirflowView.tsx`, `site.ts`, the vite proxy, the sign-out loop |
| dev and browser-test wiring for a tool | `scripts/lib-airflow.sh`, `dev.sh`, `e2e-run.sh`, step 14 of `workflow.spec.mjs` |
| deploy | `../loamz-deploy/roles/airflow` and `roles/mlflow`, `docs/ops/airflow.md` |
