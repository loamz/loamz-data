# 0010: Workspace editor and git

Status: agreed 14 Nov. The Workspace is where people keep and run their code. It is an **embedded editor service**, not an editor we write.

## Decision

Use **OpenVSCode Server** (MIT): VS Code in the browser with a file tree, tabs, terminal, extensions and the Source Control panel, so git (clone, branch, diff, merge, commit, push, worktrees) is real git with nothing for us to build. The console embeds it in a frame on the Workspace page.

Rule behind it: if an open-source service under Apache-2.0 or a similar licence fits, use it (`CLAUDE.md`). We write the seam (sign-in, authorization, audit), not the editor and not a git client. An earlier plan to talk to GitHub's REST API from the server was dropped for this reason.

Candidates looked at: code-server (MIT, same family, one editor per person: equal fit), Eclipse Theia (EPL-2.0, embeddable, more work to wire), Coder (AGPL-3.0; runs a fleet of workspaces for teams: heavy, and the licence needs the owner's OK; revisit past about 10 users), WEDE (too young), a CodeMirror editor of our own (what we had: single file, no git).

## What a person gets

Explorer, tabs, search, terminal, Python and SQL support, any VS Code extension from the open registry, git panel and `git` in the terminal. The editor's files persist per person and workspace.

## The seam (what we build)

1. **Reach**: the editor is never reachable except through the console's own address. Caddy (Apache-2.0) serves `/ide/` with `forward_auth` to a small server route that checks the person's session (a short-lived cookie the console obtains with the person's token) and that they belong to the workspace, then proxies HTTP and WebSocket to that person's editor. The editor listens on a private network only.
2. **One editor per person**: a container per person and workspace, with its own persistent disk, no host mounts, an unprivileged user and a gVisor runtime where available. For the beta, the people are the few on the deploy list; a lifecycle manager (start, idle stop, delete) comes with scale.
3. **Data and compute**: the editor's terminal has the `loamz` command line and SDK (sign-in with the person's token), so code runs on governed compute (`loamz run file.py`) and reads data through the API. Files in the editor are code, not data.
4. **Audit**: opening the Workspace and starting or stopping an editor are audited; what happens inside the editor is the person's own.

## Development today

`docker compose -f deploy/dev/compose.yml up -d ide` runs it on `127.0.0.1:3100` with no sign-in (loopback only); `scripts/dev.sh` seeds its settings and points the console at it (`VITE_IDE_URL`). Production (the auth proxy, per-person containers, the `loamz` image) is the next step.

## Not now

Real-time collaboration, a fleet manager (Coder), editors on customer machines, syncing editor files to volumes.
