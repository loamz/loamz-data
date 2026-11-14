# 0010: Workspace editor and git folders

Status: agreed 14 Nov. Goal: the Workspace is where people keep and run their code: a real editor over files in volumes, and folders connected to a git repository.

## What a person can do

1. Open several files in tabs, edit, see unsaved changes, save with Ctrl+S; create, rename, move, delete files and folders from a tree; search file names; open a file's folder history. Python, SQL, Markdown, JSON, YAML and text get highlighting; a CSV or Parquet file opens as a preview.
2. Connect a **git folder**: a folder in a volume that mirrors a repository branch. See what changed, pull, commit and push, switch or create a branch. A file in a git folder runs like any other (`Run file`, `Schedule`).
3. Everything is checked as that person: a git folder is the owner's; its files are a volume's files, so the volume's access rules apply.

## How it works

Files stay in volumes (`volumes/{id}/files/…`, already built). A git folder adds a small record and talks to the git host's **HTTPS API** (GitHub first; the host is a trait, so GitLab is one more implementation). No `git` program runs on the server and nothing is cloned to its disk: a pull reads the branch's tree and writes changed files into the volume; a commit sends the changed files as one commit (blobs, tree, commit, update of the branch). Only fast-forward updates are made: if the branch moved, the answer is "pull first".

- **What changed** is computed by comparing each file's git blob hash (`sha1("blob <len>\0" + bytes)`) with the hash recorded at the last pull or commit (`git_files`). Added, modified, deleted.
- **Pull** with local changes: files changed only remotely are updated; a file changed on both sides is reported as a conflict and left alone.
- **Credentials**: a person's own access token for the host, written to OpenBao (write-only, never returned) under `loamz-data/git/<workspace>/<person>`. The server calls only the allowed hosts (`LOAMZ_DATA_GIT_HOSTS`, default `github.com`), never an address a person types.
- **Limits**: 2,000 files and 5 MiB a file in a git folder; a commit of up to 200 changed files.

## API (all below `/api/v1/workspaces/{ws}/git`, owner only)

| Call | Does |
|---|---|
| `PUT /credential` `{host, token}` · `GET /credential` · `DELETE /credential` | save, check (`{host, set}`), remove the person's token |
| `POST /folders` `{volume, path, repo, branch?}` | connect and do the first pull; `repo` is `owner/name`; 201 with the folder |
| `GET /folders` | the caller's git folders |
| `GET /folders/{id}/status` | `{branch, commit, changes: [{path, state}], behind}` |
| `POST /folders/{id}/pull` | `{updated, conflicts: [path]}` |
| `POST /folders/{id}/commit` `{message, paths?}` | commit the changes (or only `paths`) and push; `{commit}`; 409 if the branch moved |
| `GET /folders/{id}/branches` · `POST /folders/{id}/branch` `{name, from?}` · `POST /folders/{id}/checkout` `{branch}` | list, create (and switch), switch (needs no local changes) |
| `DELETE /folders/{id}` | disconnect; the files stay |

## Order of work

1. **Editor** (web only): tabs, tree with folders and menus, preview for data files, find a file, keyboard shortcuts.
2. **Git server side**: table, service, host trait with a GitHub implementation, routes, OpenAPI, tests against a fake host.
3. **Git in the editor**: a Git panel (branch, changes, commit box, pull, push), connect dialog, token setup.

## Not now

Merge and rebase, history graph, diff of a file beside its editor (a later step), git hosts other than GitHub, large files, submodules, environments (Python packages) as their own object.
