# 0010: The Workspace (code editor), full plan

Status: agreed 14 Nov. Owner: the lead.
Update, 6 Dec 2026: DuckDB replaced by Polars.

Update, 6 Dec 2026: Modal (serverless compute) is removed, with no fallback: compute is the machine agent, with the Polars Nanook engine for SQL. The Modal and serverless parts below are history.

## What done looks like

Ana opens **Workspace** in a workspace site. In under five seconds she is in her own editor (VS Code in the browser), signed in as herself.

1. She sees **Home** (hers), **Shared** (the workspace's) and **Repos** (git folders). They are folders in volumes, so access rules and audit apply.
2. She writes `common/clean.py` in Shared and imports it from a notebook and from a script.
3. In a notebook she picks compute `this-machine`, runs `%sql SELECT * FROM nyc.main.trips LIMIT 10`, gets a table, and works on it with pandas.
4. She runs `etl/daily.py` on compute from the editor. The run shows in the console's Runs page. She schedules it from the editor.
5. The job imports `common/clean.py` and uses environment `ml` (scikit-learn), with no network on compute.
6. She clones a private repository, branches, commits and pushes, without pasting a token twice.
7. Bob cannot reach Ana's editor or Home. Removing Ana from the workspace stops her editor and her token at once.
8. An idle editor stops by itself, and opening it again brings everything back.

## Decisions already taken

- **The editor is a service, not ours:** OpenVSCode Server (MIT). Fallback: code-server (MIT), the same VS Code core, a drop-in if OpenVSCode's upkeep slows. Rule: open source first (`CLAUDE.md`).
- **Candidates rejected:**
  - JupyterLab/JupyterHub: weaker for `.py`, `.sql` and project files.
  - Coder: AGPL and heavy for a few people.
  - Eclipse Theia: more wiring.
  - Our own CodeMirror editor: single file, no git.
- **Code lives in volumes**, so the editor and compute see the same files and every file is governed.
- **We write the seams** (sign-in, authorization, audit, run on compute), never the editor or git.

## What each person needs, and where the plan gives it

| Who | Needs in the Workspace | Given by (stage) |
|---|---|---|
| **Data engineer** | `.py`/`.sql` projects with packages in a shared `common/`; tests (`pytest`) in the terminal; run on compute; schedule; secrets for sources (a database password) without putting them in code; pipelines kept in git and deployed as code; from a failed run straight to the line that broke | 2, 3, 6, 9; secrets in 3; failed run → file at line in 10 |
| **Analyst** | `.sql` files with **completion of catalogs, tables and columns**; run a selection on a compute; see rows, chart them, export CSV; saved queries and `.sql` files are the same thing | 3, 4 |
| **ML engineer / data scientist** | notebooks; read tables into pandas/polars/DuckDB fast; MLflow tracking that just works (no tracking URI or token to set); packages like scikit-learn or torch on compute; compare runs, register models | 1 (presets), 4, 5, 7 |
| **AI / GenAI engineer** | prompts from the registry by alias; traces sent automatically (OTLP preset); evaluations from a notebook; write a function and publish it as an **agent tool**; their own AI assistant (Claude Code, Codex…) signed in with their subscription, with Loamz tools that only see what the person may see | 1 (presets), 7, 8 |
| **Admin** | who has an editor running, stop one; which extensions, environments and egress are allowed; idle stop and limits; audit | 10, 11 |
| **Agents (Loamz Agents, later)** | work on a repo branch or worktree as a service principal, run tests, open a change for a person to review | 12 |

## Two computes: the editor, and where work runs

| | Editor compute | Run compute |
|---|---|---|
| What runs there | VS Code: typing, files, git, terminal, extensions | queries, scripts, jobs, and notebook cells once the kernel moves |
| Who chooses it | nobody: one small editor per person on our host | the person: **Attach compute** picker in the status bar (machine or serverless SQL), as in Databricks |
| Touches data | never directly; only through the API as the person | yes, with the run's narrowed rights |
| Size | about 0.5 CPU and 1 GB, idle-stopped | what the compute target is |

**Picking compute in the GUI, the way VS Code picks a Python interpreter** (the Loamz extension, using VS Code's standard extension API):

| Where | What you see | VS Code API used |
|---|---|---|
| **Notebook, top right "Select Kernel"** | Under **Loamz compute**: `this-machine · running`, `nyc-warehouse · serverless · stopped`; picking one attaches the notebook (offering to start a stopped one) | notebook controllers (`notebooks.createNotebookController`), which put entries in the kernel picker |
| **Status bar** (beside the Python interpreter) | `⚡ Compute: this-machine`; click opens the list with state, size and what it runs (SQL, jobs) | status bar item, quick pick |
| **Command palette** | `Loamz: Select Compute`, `Loamz: Start Compute`, `Loamz: Run File on Compute`, `Loamz: Run SQL Selection` | commands |
| **Editor title of a `.py` or `.sql` file** | a ▶ "Run on Loamz compute" button, next to VS Code's own Run | editor title menu |
| **Explorer, right click a file** | `Run on Loamz compute`, `Schedule…` | explorer context menu |

**What a pick does:**
- A **SQL cell** or `.sql` file runs as a statement on the chosen compute. This needs no kernel, so it works from stage 3 or 4.
- A **Python cell** runs on the compute from stage 4b. Before that, Python cells use the editor's light kernel, and the picker says so.

**How "attach" works:**
- The picker's choice is saved in the notebook's metadata, or per folder in `.loamz/settings.json`.
- It is given to the terminal and the kernel as `LOAMZ_COMPUTE`.
- Every SDK and CLI call uses it unless told otherwise.
- The equivalent of Databricks' `spark.sql("select * from c.s.t")` is `loamz.sql("select * from c.s.t")`, or a `%sql` cell. The statement runs on the attached compute, and only the result comes back as a DataFrame. This works today.
- **Run file** sends a whole script to the attached compute as a job.
- **Notebook on compute** (stage 4b): the notebook's kernel runs on the attached machine, inside a runner sandbox (Jupyter Kernel Gateway, BSD). Every cell then runs where the data is, as in a Databricks notebook.
  - It is reached by the editor through the Data server and the agent's own outbound connection; the machine still never accepts inbound connections.
  - The editor's light kernel stays only as a fallback, for small work on results.

## Every Loamz service from inside the editor

The editor is a front door to the platform, not a separate tool. Every service is reachable from inside the editor, as the person, through the same public API, with no back door.

**One identity.** The editor token (stage 1), written to a file, is read by the SDK, the CLI, MLflow, OTLP, rclone, git and the extension.

**Four ways in:**
- **SDK** in notebooks and scripts (`import loamz`), including a small `loamz` helper for notebooks, like Databricks' `dbutils`.
- **CLI** in the terminal (`loamz …`).
- **The Loamz extension:** panels and commands.
- **The MCP server:** for the AI assistant.

| Service | SDK / notebook | CLI | Extension (what you see) | Stage |
|---|---|---|---|---|
| Catalog (browse, search, describe, who can see) | `loamz.catalogs()`, `loamz.table("nyc.main.trips").describe()` | `loamz ls`, `loamz describe` | Catalog panel: tree, search, columns, access, "Insert name" | 3–4 |
| SQL on a compute | `loamz.sql(q, compute=)`, `%sql` → DataFrame | `loamz sql` | Run SQL selection or file, results grid, export | 3–4 |
| Tables (read fast, write) | `TableHandle.duckdb()` (vended read credentials), `import_file`, write through a job | `loamz import` | Preview rows; "Import file into table" | 4 |
| Files and volumes | `/workspace` folders (synced), `loamz.files(...)` | `loamz cp` | Home, Shared, Repos in the Explorer; any volume by name | 2 |
| Compute | `loamz.computes()`, start serverless | `loamz compute ls/start` | Compute picker in the status bar, state, start | 3 |
| Jobs and runs | `loamz.run(file, python_path=, env=)` | `loamz run`, `loamz runs`, `loamz logs` | Run file, Runs panel (state, logs, open in console), cancel | 3 |
| Schedules and workflows | `loamz.schedule(...)` | `loamz schedule`, `loamz deploy` (`loamz.yml`) | Schedule file, pipeline view of `loamz.yml` | 3, 9 |
| Secrets for runs | `loamz.secret("pg")` (inside runs only) | `loamz secret set` (write-only) | Secrets list (names only) | 3 |
| Environments | `env=` on runs and notebooks | `loamz env build` | Environment picker | 5 |
| MLflow: experiments, models, prompts, traces, evaluation | the standard `mlflow` client, already pointed at the workspace | `mlflow` | Experiments and Models panels linking to the console | 1, 7 |
| Functions as agent tools | `loamz.function("f").call(...)` | `loamz function deploy` | Functions panel, "Deploy as tool" | 7 |
| AI assistants (the person's own: Claude Code, Codex, Cline; Loamz Agents later) | — | `claude`, `codex` | their own panel, with Loamz tools through the MCP server | 8 |
| Audit (your own actions, an object's history) | `loamz.audit(...)` | `loamz audit` | History on an object | 10 |

**Work behind this:**
- Fill the SDK and CLI gaps: `run`, `runs`, `logs`, `compute`, `schedule`, `secret`, `function`, `files`, `ask`, `audit`, `sql(compute=)`. Each is a thin call to an existing route.
- One extension that shows them.
- The MCP server exposes the same calls to the assistant.

Rule: **if the console can do it, the editor can do it by code, by command or by panel, with the same checks.**

## Architecture

```mermaid
flowchart LR
  B["Browser<br/>w-&lt;ws&gt;.data.loamz.com"] -->|"/ide/* (iframe)"| C["Caddy"]
  C -->|"forward_auth"| S["Data server<br/>session check"]
  C -->|"HTTP + WebSocket"| E["Ana's editor<br/>OpenVSCode in gVisor"]
  S -->|"start / stop"| M["Editor manager<br/>(Docker API)"]
  M --> E
  E -->|"editor token"| API["Data API<br/>SQL, jobs, catalog"]
  E <-->|"WebDAV (sync)"| D["Volumes<br/>Home, Shared, Repos"]
  API --> R["Compute<br/>(runner, gVisor)"]
  R -->|"reads /inputs/&lt;volume&gt;"| D
  E -->|"git credential helper"| S
  S --> V["OpenBao<br/>git tokens"]
```

| Piece | Open source used | Licence | What we write |
|---|---|---|---|
| Editor | OpenVSCode Server | MIT | image, default settings, pinned version |
| Notebooks, Python, lint | Jupyter, Python, basedpyright, Ruff, SQLTools from Open VSX | MIT | the list we preinstall |
| Proxy and sign-in gate | Caddy `forward_auth` | Apache-2.0 | one auth route on the server |
| Isolation | gVisor (`runsc` runtime) | Apache-2.0 | runtime config |
| Start/stop editors | Docker Engine API via `bollard`, behind a socket proxy | Apache-2.0 | a small manager: start, stop, inspect labelled containers only |
| Files to and from volumes | WebDAV via `dav-server` on the server; rclone in the editor | Apache-2.0, MIT | a WebDAV filesystem over the volumes service |
| Remote kernels (later) | Jupyter Kernel Gateway | BSD-3 | start it in a compute sandbox |
| Git | git, credential helper protocol | GPL-2.0 (tool, unchanged) | `git-credential-loamz` |
| Our editor extension | — | ours | compute picker, run file or selection, catalog tree, runs view |

## Key decisions (recommendation first)

| # | Question | Recommendation | Alternatives and why not |
|---|---|---|---|
| D1 | Where do editors run? | **Beta:** a small editor pool on our host, isolated (gVisor, limits, no docker socket, egress allow-list). Editors hold code, and data reaches them only through the API as the person. **Later:** an editor can run on the customer's compute machine, reached through the agent's outbound connection | Customer compute now: needs a tunnel through the agent first (stage 9). Decided by the owner: our host for the beta |
| D2 | How does the editor reach code files? | **WebDAV seam on the Data server over volumes**, with the editor token; rclone in the editor syncs Home, Shared and Repos both ways (mount when gVisor allows FUSE). Every file operation is authorized and audited | Raw S3 credentials to the editor: bypasses per-file audit. Editor-local disk: compute cannot import it |
| D3 | Where are Home, Shared and Repos? | A **system catalog per workspace** (`workspace`, reserved name) with schema `files`: volume `shared` (members read, contributors write, admins manage) and one volume per person `home_<name>` (owner only); Repos are folders in Home | Free choice of volume: no common place for `common/`. A folder-level ACL: volumes are the unit of access today |
| D4 | Who is the editor, to the API? | An **editor token** (`et_…`): the person's rights confined to this workspace, about 12 hours, rotated each time the Workspace opens, revoked on stop or unassign; written to a file in the editor, never in the URL | Keycloak refresh tokens in the editor: longer-lived and broader (all workspaces) |
| D5 | Where does code run? | **v1:** SQL through the API on the chosen compute; Python in the editor itself (light work on results); scripts and jobs on compute with `loamz run`. **v2:** a notebook kernel on compute (Kernel Gateway in a runner sandbox) | Kernel on compute first: needs the agent tunnel and interactive sessions on the runner; large |
| D6 | Who starts editors? | A **separate small manager service** (Docker API through a socket proxy limited to labelled containers); the Data server asks it to start, stop and report | The server holding the Docker socket: one bug becomes root on the host. Kubernetes: later, if ever |
| D7 | Extensions | **Open VSX only**; a preinstalled set; an admin allow-list per workspace; a mirror later | Microsoft's marketplace: its terms forbid use outside Microsoft products. Pylance is Microsoft-only, so basedpyright stands in |
| D8 | Network from editors | **Deny by default** through an egress proxy; allowed: the Data API, Open VSX, a PyPI mirror, the allowed git hosts | Open egress: the editor becomes a way out for data |
| D9 | Packages for compute | **Environments**: a requirements list resolved to wheels into a volume, picked by name on a run | `pip install` at run time: compute has no network |

## Stages (each ends with `make quick` green and the browser test extended)

| # | Stage | Scope | Done when |
|---|---|---|---|
| 0 | Seam spike | OpenVSCode under `--server-base-path /ide` behind Caddy `forward_auth` with WebSockets; `--connection-token-file`; OpenVSCode under gVisor; rclone ↔ a WebDAV prototype; where VS Code web keeps user settings | each works or has a named replacement |
| 1 | Who you are | session route `POST /workspaces/{ws}/ide/session` (start or wake, mint editor token `et_…` = the person's rights confined to the workspace, about 12 hours, HttpOnly cookie for `/ide/`); auth route for Caddy; editor manager (Docker API via `bollard` behind a socket proxy, labelled containers only); **presets** written into the editor: `LOAMZ_URL`, token file, workspace id, `MLFLOW_TRACKING_URI`/`_TOKEN`, OTLP endpoint and headers, git name and email; audit open/start/stop; unassign stops the editor | `loamz whoami` says Ana; `mlflow.start_run()` works with no setup; Bob gets 404 at Ana's editor |
| 2 | Code in volumes | system catalog `workspace` (reserved) with schema `files`: volume `shared`, one `home_<name>` per person, Repos inside Home; made for every workspace; WebDAV filesystem (`dav-server`, Apache-2.0) over the volumes service with the same checks and audit as the file API; rclone sync in the editor image | a save in the editor shows in the console in seconds and back; read-only where the person may only read |
| 3 | Run on compute | **Attach compute** (status-bar picker, saved per notebook or folder, `LOAMZ_COMPUTE`, default for every SDK and CLI call); `python_path` on jobs and the runner (folders of readable volumes added to `PYTHONPATH`); `loamz run file.py --compute X --python-path common`; **secrets for runs** (`loamz.secret("pg")`, kept in OpenBao, granted like an object, given to the run, never shown); **Loamz extension v1**: compute picker in the status bar, Run file, Run SQL selection, Runs view linking to the console, Schedule file | a job importing `common/clean.py` and reading a secret runs from the editor and shows in Runs |
| 4 | SQL and notebooks | Jupyter extension preinstalled; `%sql` magic and `loamz.sql(..., compute=)` → DataFrame; **schema-aware SQL completion** (catalog, table, column names served by our extension from the API); catalog tree (insert name, preview rows); CSV viewer (Rainbow CSV, MIT); results export | the notebook journey works; typing `nyc.main.` offers `trips` and its columns |
| 4b | Notebook on compute | a kernel session as a new kind of run on a machine: the runner starts Jupyter Kernel Gateway in a gVisor sandbox with the person's narrowed token, the attached environment and readable volumes; a **tunnel over the agent's outbound connection** (the server relays the Jupyter protocol, the machine accepts nothing inbound); the Loamz extension lists "Loamz: this-machine" as a kernel; session idle stop and limits; audited start and stop | a notebook attached to `this-machine` runs `df = loamz.sql("select * from nyc.main.trips")` then `df.describe()`, and both cells execute on the machine (checked by its hostname) |
| 5 | Environments | environment object (name, requirements); a build that resolves wheels into a volume; `env=` on runs and notebooks; a workspace default | `import sklearn` in a job with `env=ml`, no network |
| 6 | Git | `git-credential-loamz` (asks the server with the editor token for the person's host token in OpenBao); a page to save it; commit identity from the account; runs from a git folder record the commit | clone, branch, commit, push to a private repo, token typed once |
| 7 | ML and GenAI loops | check the presets end to end: experiments and models from the editor, traces from a notebook, `genai.evaluate`, prompts by alias; `loamz function deploy fn.py` publishes a function as a governed agent tool (built on the functions work in main) | each loop runs from a notebook and shows in the console's AI screens |
| 8 | Bring your own AI assistant | People install the assistant they pay for from Open VSX and sign in with their own subscription. Checked on Open VSX: **Claude Code** (Anthropic) and **Codex** (OpenAI, the `chatgpt` extension), both free to install under their makers' terms; open ones Cline and Continue (Apache-2.0) take a key. Their CLIs (`claude`, `codex`) work in the terminal. **GitHub Copilot is not on Open VSX** and its terms tie it to Microsoft's VS Code, so it is not offered in the browser editor. Our seam: a per-workspace admin switch "allow AI assistants" with the providers allowed (adds their sign-in and API hosts to the egress list, audited); the **Loamz MCP server**, registered automatically, so any assistant gets catalog, schema, SQL on a compute and runs as the person; the console says plainly that the assistant's provider sees the code and results it is shown. We do not ship proprietary extensions in our image (they are installed by the person). Loamz Agents becomes one more choice later | Ana installs Claude Code, signs in with her subscription, and asks it for a query on `nyc.main.trips`; it uses the MCP tools, runs on compute, and cannot see what Ana cannot; with the switch off, the providers' hosts are unreachable |
| 9 | Pipelines as code | `loamz.yml` in a repo declares jobs, schedules and workflows (0009); `loamz deploy` creates or updates them as the person; `loamz test` runs `pytest` on compute | a push plus `loamz deploy` updates a scheduled job from the repo |
| 10 | Settings, admin, UX | theme follows the console; workspace defaults (extensions, environment, compute, egress) on the admin page; admin list of running editors with stop; deep links: open file, "Edit source" on a job, a failed run opens the file at the traceback line; states: starting, stopped, failed, not set up | each link lands on the right file and line; admin can stop Bob's editor |
| 11 | Hardening and ops | idle stop, disk quota, CPU/memory limits, egress proxy (deny by default), metrics, pinned image `deploy/ide/Dockerfile`, upgrade check, `ide` role in `loamz-deploy` | a stopped editor costs nothing and restarts with its files; a clean host comes up from the role |
| 12 | Later | editors on customer compute (reusing the 4b tunnel); kernels on serverless (Modal sandboxes); live co-editing; agents on branches and worktrees | decided after the beta |

Order:
- **Core (useful and safe):** 0, then 1, then 2, then 3. Stage 3 includes **Attach compute**.
- **Databricks-like notebooks:** 4, then 4b. The tunnel in 4b is the largest new piece.
- **After 3, in parallel:** 5 to 8.
- **Before anyone but the owner uses it:** 11.

### Stage 0 result (14 Nov)

Proven locally with `gitpod/openvscode-server` and `caddy:2` on a private network (editor not published):
- `--server-base-path /ide` works; Caddy `handle /ide/*` with `forward_auth` to a route that checks a cookie, then `reverse_proxy ide:3000`.
- No cookie: 401. Wrong cookie: the workbench does not load and no WebSocket opens. Right cookie: the workbench loads and two WebSockets run through the proxy.
- The editor needs no token of its own on a private network behind the gate (`--without-connection-token` is the image default).
- Still to check in later stages: gVisor runtime, rclone against WebDAV, where VS Code web keeps user settings (the browser, so the theme hand-off needs the extension).

### Built so far (15 Nov)

| Stage | State |
|---|---|
| 0, 1, 2 | Done: per-person editor behind the door, editor token, code in volumes synced both ways. |
| 3 | Done: Attach compute, `python_path`, `loamz run/runs/logs/compute/schedule`, the Loamz extension (status bar, Runs and Catalog views). Secrets for runs are not built. |
| 4 | Partly: SQL notebooks, `%sql`, schema-aware completion. Kernel on compute (4b) is not built. |
| 5 | Not built (environments). |
| 6 | Git: `git-credential-loamz`, the token page (Files tab, "Git access"), commit identity from the account. Done. |
| 7 | MLflow from the editor with no setup (`MLFLOW_TRACKING_AUTH=loamz`). Traces and functions as tools not yet checked from the editor. |
| 8 | Not built (the MCP server and the allow-AI switch). People can install Claude Code or Codex from Open VSX today. |
| 11 | Idle stop is built (no browser connected for 30 minutes). Disk quota, egress proxy, the `ide` role and a manager without the Docker socket are not. |

The Workspace page is one tab bar: Files, then one tab per editor window.

## Security

| Risk | Control |
|---|---|
| Someone else's editor reached | Caddy asks the server on every request and WebSocket; cookie HttpOnly, Secure, SameSite=Strict, path `/ide/`; the editor also has its own connection token; editors listen on a private network only |
| Code in the editor attacks the host | gVisor, non-root, read-only root filesystem, no host mounts, no Docker socket, CPU, memory and disk limits |
| Data leaves through the editor | egress deny by default; data reaches the editor only through the API as the person, who could download it anyway; every file operation goes through WebDAV and is audited |
| A token leaks | editor token confined to one workspace, short-lived, rotated, revoked on stop and unassign; git tokens never written to disk (the credential helper asks each time) |
| The console is framed elsewhere | CSP `frame-ancestors` lets only the workspace's own origin frame `/ide/` |
| An extension misbehaves | Open VSX only, an allow-list, versions pinned in the image |
| Shared folder abuse | Shared is a volume: contributors write, everyone else reads; its history is in the audit |

## Running it

- **Resources:** about 300 to 500 MB of memory per open editor, more with notebooks. The beta (owner plus three people) fits on the existing host.
- **Starting:** about 3 to 5 seconds from stopped. The console shows "Starting your editor…".
- **What is kept:** code in volumes (backed up with them); the editor's own settings and extensions on a small disk per person (rebuilt from defaults if lost).
- **Upgrades:** OpenVSCode and the extensions are pinned in `deploy/ide/Dockerfile`; an upgrade is a new image, checked by the browser test.

## Tests

| Stage | Proof |
|---|---|
| 1 | integration tests for the session and auth routes (wrong person, wrong workspace, expired cookie, unassigned person); browser test: `whoami` shows the person |
| 2 | WebDAV tests on SQLite and Postgres with the same checks as the file API; round trip editor ↔ console |
| 3 | runner test: `python_path` imports; smoke: a job importing a shared module |
| 4 | browser test: a notebook `%sql` cell returns rows |
| 5 | smoke: an environment's package imports with no network |
| 6 | test against a local git server (Gitea, MIT) instead of GitHub |
| 8 | idle stop and restart keep files; limits enforced |

## Risks

- **OpenVSCode's upkeep:** fallback to code-server, since both are the same VS Code core.
- **No Pylance:** basedpyright gives types and completion. This is good, though not Microsoft's best.
- **Sync conflicts (two-way):** last writer wins, the other copy is kept as `name (conflict).py`, and both are shown. A mount (no sync) removes this once FUSE works under gVisor.
- **Editors on our host** use our CPU and run customer code. They are fine for the beta, and are the reason for stage 9.
- **Scope:** stages 0 to 3 are the useful core. Notebooks, environments and git build on them, not before them.

## Reuse (do not rebuild)
- SDK and CLI: `sdk/src/loamz/client.py`, `sql.py` (`Rows.to_pandas`), `duck.py` (`TableHandle.duckdb()`), `cli.py` (`loamz sql`, `ls`, `whoami`).
- Runner mounts readable volumes at `/inputs/<name>` (`server/runner/src/spec.rs:112`); a job naming a file already adds its volume to `reads` (`resolve_job_file`, `server/server/src/compute/service.rs`).
- Token patterns: service principal tokens `lsp_` (`governance/workspaces/principals.rs`) and job tokens `jt_`, checked in `iam::require`: the model for `et_`.
- Write-only secrets in OpenBao: storage credentials (`governance/storage/locations`) for git tokens and run secrets.
- Volume file API and checks (`storage/volumes/`) under WebDAV.
- MLflow gateway and OTLP endpoint (`server/server/src/ai/mlflow/`), functions (merged), schedules (`governance/lifecycle/`).

## Decided by the owner (14 Nov)
1. **Editors run on our host, isolated**, for the beta; customer compute later (stage 12).
2. **AI assistant: bring your own.** People pick an assistant extension and sign in with their own subscription (Claude Code, Codex; Copilot is not possible in this editor). Loamz Agents is a later option.
3. **Egress:**
   - Allowed: public PyPI, Open VSX, the allowed git hosts, and the AI providers an admin allows.
   - Everything else is denied.
