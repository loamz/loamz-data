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

| Stage | What | Open source used | We write | Done when |
|---|---|---|---|---|
| 1. Who you are | One editor per person; it knows the person and the workspace: `LOAMZ_URL`, a short-lived `LOAMZ_TOKEN` (renewed), git name and email set from the account. Behind the auth proxy (`forward_auth`), private network, own disk | OpenVSCode Server, Caddy, gVisor | the session route, the token handout, the per-person start/stop | `loamz whoami` in the editor's terminal says Ana; Bob cannot reach Ana's editor |
| 2. Notebooks and scripts | `.ipynb` notebooks and `.py` scripts in the editor; a cell or file runs SQL on a chosen compute against the catalog and shows rows | Jupyter extension (Open VSX), `loamz` SDK, pandas | `compute=` on SDK `sql()`, a `%sql` magic, `loamz run file.py --compute`, a small **Loamz** editor extension: status-bar compute picker, catalog tree with a Query action | open a notebook, pick `this-machine`, `%sql SELECT * FROM nyc.main.trips LIMIT 10`, see a table |
| 3. Settings | Three layers (below) | VS Code settings | admin defaults page, theme hand-off | theme follows the console, defaults apply to new editors |
| 4. Git | Clone, branch, commit, push as the person; credentials never in files | git, a credential helper | a helper that reads the person's host token from OpenBao | push to a private repo with no token typed twice |
| 5. Hardening | idle stop, disk quota, audit of start/stop and opens, resource limits | gVisor, cgroups | lifecycle manager | a stopped editor costs nothing and restarts with its files |
| 6. Governed files (optional) | shared folders and run-from-volume | rclone mount or sync | the seam | a file in a shared folder can be scheduled |

### Settings: three layers

1. **Console** (theme, the workspace you are in): kept in the console, per browser.
2. **Editor** (theme, font, keys, extensions): VS Code's own settings, per person, kept with the editor's disk. The editor does not read the console's theme. Until stage 3 both follow the browser's light or dark setting; then the console passes its choice in the editor's address and a tiny extension applies it.
3. **Workspace defaults** (set by an admin on the Settings page): the extension list, Python version and packages, default compute, allowed git hosts. They apply to every new editor in the workspace and cannot be turned off by a person.

## Not now

Real-time collaboration, a fleet manager (Coder), editors on customer machines, syncing editor files to volumes.
