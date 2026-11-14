# 0010: Workspace editor and git

Status: agreed 14 Nov. The Workspace is where people keep and run their code. It is an **embedded editor service**, not an editor we write.

## Decision

Use **OpenVSCode Server** (MIT): VS Code in the browser with a file tree, tabs, terminal, extensions and the Source Control panel, so git (clone, branch, diff, merge, commit, push, worktrees) is real git with nothing for us to build. The console embeds it in a frame on the Workspace page.

Rule behind it: if an open-source service under Apache-2.0 or a similar licence fits, use it (`CLAUDE.md`). We write the seam (sign-in, authorization, audit), not the editor and not a git client. An earlier plan to talk to GitHub's REST API from the server was dropped for this reason.

Candidates looked at: code-server (MIT, same family, one editor per person: equal fit), Eclipse Theia (EPL-2.0, embeddable, more work to wire), Coder (AGPL-3.0; runs a fleet of workspaces for teams: heavy, and the licence needs the owner's OK; revisit past about 10 users), JupyterHub + JupyterLab (BSD-3; gives per-person hosting and Keycloak sign-in for free and is the best notebook tool, but a weaker editor for `.py`, `.sql` and project files, which most work is; VS Code runs notebooks too, through the Jupyter extension on Open VSX), WEDE (too young), a CodeMirror editor of our own (what we had: single file, no git).

## What a person gets

Explorer, tabs, search, terminal, Python and SQL support, any VS Code extension from the open registry, git panel and `git` in the terminal. The editor's files persist per person and workspace.

## The seam (what we build)

1. **Reach**: the editor is never reachable except through the console's own address. Caddy (Apache-2.0) serves `/ide/` with `forward_auth` to a small server route that checks the person's session (a short-lived cookie the console obtains with the person's token) and that they belong to the workspace, then proxies HTTP and WebSocket to that person's editor. The editor listens on a private network only.
2. **One editor per person**: a container per person and workspace, with its own persistent disk, no host mounts, an unprivileged user and a gVisor runtime where available. For the beta, the people are the few on the deploy list; a lifecycle manager (start, idle stop, delete) comes with scale.
3. **Data and compute**: the editor's terminal has the `loamz` command line and SDK (sign-in with the person's token), so code runs on governed compute (`loamz run file.py`) and reads data through the API. Files in the editor are code, not data.
4. **Audit**: opening the Workspace and starting or stopping an editor are audited; what happens inside the editor is the person's own.

## Development today

`docker compose -f deploy/dev/compose.yml up -d ide` runs it on `127.0.0.1:3100` with no sign-in (loopback only); `scripts/dev.sh` seeds its settings and points the console at it (`VITE_IDE_URL`). Production (the auth proxy, per-person containers, the `loamz` image) is the next step.

## Plan to a full Workspace

Code is reused by importing: a `common/` package, project folders, a `utils.py`. For that, **the editor and compute must see the same files**, so code lives in a **volume** (governed like any object) and the editor works on a synced copy of it. A file kept only on the editor's own disk could not be imported by a job.

| Stage | What | Open source used | We write | Done when |
|---|---|---|---|---|
| 1. Who you are | One editor per person; it knows the person and the workspace: `LOAMZ_URL`, a short-lived `LOAMZ_TOKEN` (renewed), git name and email from the account. Behind the auth proxy (`forward_auth`), private network | OpenVSCode Server, Caddy, gVisor | the session route, the token handout, per-person start and stop | `loamz whoami` in the editor's terminal says Ana; Bob cannot reach Ana's editor |
| 2. Shared code | Code folders live in a volume: a shared `common/` (everyone reads, contributors write) and a personal folder. The editor syncs them both ways. A run names `python_path` folders and imports from them | rclone (sync, with the person's scoped storage credentials) | `python_path` on jobs and the runner, the sync setup in the editor image | `from common.utils import clean` works in a script run on compute, and an edit in the editor shows in the next run |
| 3. Notebooks and scripts | `.ipynb` and `.py` in the editor; a cell or file runs SQL on a chosen compute against the catalog and shows rows | Jupyter extension (Open VSX), `loamz` SDK, pandas | `compute=` on SDK `sql()`, a `%sql` magic, `loamz run file.py --compute`, a small **Loamz** extension: compute picker, catalog tree with Query | open a notebook, pick `this-machine`, `%sql SELECT * FROM nyc.main.trips LIMIT 10`, see a table |
| 4. Environments | A named set of packages a run uses: requirements resolved to wheels in a volume (compute has no network), picked per job or notebook | pip (resolves and downloads), a wheel volume | environment object, the build step, `env=` on runs | `import sklearn` works in a job that names environment `ml` |
| 5. Settings | Three layers (below) | VS Code settings | admin defaults page, theme hand-off | theme follows the console, defaults apply to new editors |
| 6. Git | Clone, branch, commit, push as the person; a git folder is a code folder in a volume | git, a credential helper | a helper that reads the person's host token from OpenBao | push to a private repo with no token typed twice |
| 7. Hardening | idle stop, disk quota, audit of start/stop and opens, limits | gVisor, cgroups | lifecycle manager | a stopped editor costs nothing and restarts with its files |

### Settings: three layers

1. **Console** (theme, the workspace you are in): kept in the console, per browser.
2. **Editor** (theme, font, keys, extensions): VS Code's own settings, per person, kept with the editor's disk. The editor does not read the console's theme. Until stage 3 both follow the browser's light or dark setting; then the console passes its choice in the editor's address and a tiny extension applies it.
3. **Workspace defaults** (set by an admin on the Settings page): the extension list, Python version and packages, default compute, allowed git hosts. They apply to every new editor in the workspace and cannot be turned off by a person.

## Not now

Real-time collaboration, a fleet manager (Coder), editors on customer machines, syncing editor files to volumes.
