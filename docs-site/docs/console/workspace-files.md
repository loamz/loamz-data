# Code in volumes (WebDAV)

Code lives in volumes, so the editor and compute see the same files and every read, write and delete is authorized and audited like any file.

Each workspace has a reserved catalog `workspace` (schema `files`) that Loamz keeps. Nobody can create, hand over or drop it or anything in it.

| Volume | Who reaches it |
|---|---|
| `shared` | every member of the workspace reads and writes it. An admin narrows it for a member by replacing their grant with the reader role. |
| `home_<id>` | its owner only. Others get "not found". |

Both are made on first use: `PUT /api/v1/workspaces/{ws}/workspace-files` makes what is missing and says where it is.

## WebDAV

`/api/v1/workspaces/{ws}/dav/` speaks WebDAV with the person's own token (a job token is refused).

- The first path segment names the volume: `shared`, `home`, or `catalog.schema.volume` for any volume you may read.
- Methods: `OPTIONS`, `HEAD`, `GET`, `PUT` (streamed, limited like the file API), `DELETE`, `PROPFIND` (depth 0 or 1), `MKCOL`, `MOVE`, `COPY`.
- A folder exists while a file is under it, so `MKCOL` keeps nothing until a file is put inside. Locking is not offered.
- Paths with `..`, `.`, empty segments or backslashes are refused.

```bash
rclone config create loamz webdav url https://<workspace-site>/api/v1/workspaces/<ws>/dav bearer_token "$LOAMZ_TOKEN"
rclone sync ./common loamz:shared/common
```
