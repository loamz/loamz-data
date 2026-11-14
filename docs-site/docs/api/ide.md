# Ide API

Endpoints under `/api/v1/ide`.

## `GET` /api/v1/ide/auth

**The proxy's sign-in check for `/ide/` (Caddy `forward_auth`).**

Reads the cookie `loamz_ide` and the site in `X-Forwarded-Host` (a workspace's own site, `w-<id>.<base>`). Answers 200 with `X-Loamz-Person`, `X-Loamz-Workspace` and `X-Loamz-Editor` (the private address of that person's editor), 401 (no live session, or the person has left the workspace: the session is ended), 404 (the cookie is for another workspace's site), or 503 (the editor is starting). Every answer of 200 records that the editor was in use.

### Responses

| Status | Description |
|---|---|
| `200` | Reachable |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `503` | The editor is starting or not set up |

---
