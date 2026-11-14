# Workspaces API

Endpoints under `/api/v1/workspaces`.

## `GET` /api/v1/workspaces/{ws}

**One workspace, and the caller's standing in it.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}

**Rename a workspace (account admins).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `name` (`string`):

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}

**Delete a workspace and its assignments. Remove its catalogs, compute and storage settings first.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `204` | Deleted |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/functions

**List callable functions**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Visible functions the caller may execute |

---

## `POST` /api/v1/workspaces/{ws}/functions/{id}/call

**Call a function as the caller**

Requires EXECUTE and the caller's own rights on every input. Arguments are limited to 64 KiB; at most eight calls per caller may be active.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `200` | Finished function run |
| `202` | Function run is pending |

---

## `GET` /api/v1/workspaces/{ws}/people

**How to show people and service principals of the workspace (a name, and an email for a person).**

`ids` is a comma-separated list of principals (`user:<id>`, `sp:<id>`), at most 100. Anyone in the workspace may ask; only the workspace's own members, its service principals and the caller are answered, so this does not search the organization. A principal that is not answered is left out, and the caller shows its id.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `ids` | `query` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/ide/session

**Open the caller's code editor in the workspace (a session), or renew it.**

The caller must be a person in the workspace. Replaces any session the caller had here: a new cookie and a new editor token (`et_…`, the person's rights in this workspace alone, 12 hours, handed to the editor and never returned). Sets the cookie `loamz_ide` (HttpOnly, Secure, SameSite=Strict, path `/ide/`) that the proxy's sign-in check reads. Answers `state` (`starting`, `running` or `failed`), `expires_ms` and `url` (`/ide/` on the same site). An editor token cannot open a session.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | The session, and the cookie |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `503` | The editor is not set up on this server |

---

## `DELETE` /api/v1/workspaces/{ws}/ide/session

**Stop the caller's code editor and end the session.**

Fine when there is none. Clears the cookie.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `204` | Stopped |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/members

**Who is assigned to the workspace, and as what. Workspace admins.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/members

**Assign a person, group or service principal as `admin` or `user`, or change their role.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `principal` (`string`):
  - `role` (`any`):

### Responses

| Status | Description |
|---|---|
| `204` | Assigned |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/members/{principal}

**Take a principal out of the workspace. A workspace keeps one admin.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `principal` | `path` | Yes | `string` | user:<id>, group:<path> or sp:<id>, percent-encoded. |

### Responses

| Status | Description |
|---|---|
| `204` | Removed |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/service-principals

**The workspace's service principals (never their tokens). Workspace admins.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/service-principals

**Make a service principal (a BI tool, an ML app, a pipeline) of this workspace. Workspace admins.**

Its token is in the answer, once. It starts with `lsp_`, is sent as a bearer token like any other, and opens only this workspace. The principal is `sp:<id>`; give it grants and entitlements like anyone's.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `name` (`string`):

### Responses

| Status | Description |
|---|---|
| `201` | Created |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/service-principals/{id}

**Remove a service principal; its token stops working at once.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Removed |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/service-principals/{id}/token

**Give a service principal a new token (in the answer, once); the old one stops working at once.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/storage/credentials

**List storage credentials without secret material. Workspace admins.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | Credential metadata |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/storage/credentials

**Create a storage credential with a write-only secret. Workspace admins.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `name` (`string`):
  - `provider` (`string`): Other providers await conformance.
  - `endpoint` (`string`):
  - `region` (`string`):
  - `secret` (`any`):

### Responses

| Status | Description |
|---|---|
| `201` | Credential created |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |
| `422` | An RFC 9457 problem document. |
| `503` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/storage/credentials/{id}

**Read non-secret credential metadata.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Credential metadata |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/storage/credentials/{id}

**Remove a credential no location uses.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Done |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |
| `503` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/storage/credentials/{id}/check

**Check a location without returning the credential.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `200` | Usable, denied or unavailable at the checked generation |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `413` | An RFC 9457 problem document. |
| `422` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/storage/credentials/{id}/secret

**Replace the complete secret if the generation matches.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |
| `If-Match` | `header` | Yes | `string` | The strong ETag returned by GET. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `kind` (`string`):
  - `access_key_id` (`string`):
  - `secret_access_key` (`string`):

### Responses

| Status | Description |
|---|---|
| `204` | Secret replaced |
| `400` | An RFC 9457 problem document. |
| `413` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `412` | An RFC 9457 problem document. |
| `503` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/storage/locations

**The buckets and prefixes this workspace may use. Workspace admins.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/storage/locations

**Approve a bucket or a prefix of one. It may overlap no other location of the installation. Workspace admins.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `name` (`string`):
  - `credential_id` (`string`):
  - `bucket` (`string`):
  - `prefix` (`string`): A folder in the bucket, with no leading or trailing slash; empty is the whole bucket.

### Responses

| Status | Description |
|---|---|
| `201` | Created |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/storage/locations/{id}

**Remove a location.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Done |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/entitlements

**What assigned principals are entitled to.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/entitlements

**Give an entitlement (`sql-access`, `compute-create`, `sandbox-access`) to an assigned principal.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `principal` (`string`):
  - `entitlement` (`any`):

### Responses

| Status | Description |
|---|---|
| `204` | Given |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/entitlements/{principal}/{entitlement}

**Take an entitlement away.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `principal` | `path` | Yes | `string` | user:<id>, group:<path> or sp:<id>, percent-encoded. |
| `entitlement` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Removed |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/search

**Search securables the caller may see in this workspace. Hidden entries never appear in results or paging metadata.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `q` | `query` | No | `string` | Case-insensitive substring in name, description, tags or owner. |
| `kind` | `query` | No | `string` |  |
| `tag` | `query` | No | `string` | Exact tag. |
| `owner` | `query` | No | `string` | Exact principal. |
| `limit` | `query` | No | `integer` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Visible matches, sorted by name and id. No totals or paging hints are returned. |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/securables

**List what is directly inside a parent (the metastore when `parent_id` is empty) that the caller may see from this workspace.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `parent_id` | `query` | No | `string` | Empty for catalogs. |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/securables

**Create a catalog, schema, table, volume, view or function. Needs the matching CREATE privilege on the parent (CREATE CATALOG on the metastore). The creator owns it.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `kind` (`any`):
  - `definition` (`object`): Required for functions; SQL reads are derived from the statement.
  - `parent_id` (`string`):
  - `name` (`string`): Lower case letters, digits and underscores, starting with a letter.
  - `classification` (`any`):
  - `placement` (`any`):
  - `consistency` (`any`): A volume can only promise snapshot.
  - `location` (`string`): A catalog only. The name of one of the workspace's storage locations (in the installation's own bucket) to keep its data in. Leave empty for the workspace's default storage. Workspace admins only.

### Responses

| Status | Description |
|---|---|
| `201` | Created |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/securables/{id}

**One entry.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/securables/{id}

**Drop an entry and everything inside it. Needs MANAGE. The entry disappears at once; the bytes are removed by a durable task.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |

### Responses

| Status | Description |
|---|---|
| `202` | A drop task was queued |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/securables/{id}/owner

**Hand an entry to a new owner. Needs MANAGE.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `owner` (`string`):

### Responses

| Status | Description |
|---|---|
| `204` | Done |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/securables/{id}/metadata

**Replace a securable's description and tags. Needs MODIFY. Changes are audited.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `204` | Done |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/securables/{id}/policy

**The row filter and column masks of a table (empty when it has none). Needs MANAGE.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |

### Responses

| Status | Description |
|---|---|
| `200` | {row_filter, masks} |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/securables/{id}/policy

**Set the rules of a table, replacing any before them; an empty body removes them. `row_filter` keeps only the rows where it is true; `masks` shows an expression in place of a column. A rule may use columns, values, a few plain functions, `current_principal()` and `in_group('name')`; anything else is refused. Whoever manages the table sees it whole; everyone else reads it only through SQL on Loamz compute, where the rules are applied (a job or an Iceberg client is refused). Needs MANAGE.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `204` | Done |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/securables/{id}/grants

**Who holds what directly here. Needs MANAGE.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/securables/{id}/grants

**Give a principal a role (reader, contributor, owner) here. The USE privileges are placed on the catalog and schema above. Needs MANAGE.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `principal` (`string`):
  - `role` (`any`):

### Responses

| Status | Description |
|---|---|
| `204` | Granted |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/securables/{id}/grants/{principal}

**Take away everything a principal holds directly here. Needs MANAGE.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |
| `principal` | `path` | Yes | `string` | user:<id>, group:<path> or sp:<id>, percent-encoded. |

### Responses

| Status | Description |
|---|---|
| `204` | Revoked |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/volumes/{id}/files

**List the files of a volume. Needs READ VOLUME.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/volumes/{id}/files/{path}

**Download a file, always as an attachment. Needs READ VOLUME.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/volumes/{id}/files/{path}

**Upload a file (the request body is its bytes). Needs WRITE VOLUME.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `201` | Stored |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `413` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/volumes/{id}/files/{path}

**Delete one file. Needs WRITE VOLUME.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` | A securable id, or `metastore` where grants are concerned. |
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Deleted |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/workspace-files

**Make the caller's places for code in this workspace (idempotent) and say where they are.**

Makes what is missing of the reserved catalog `workspace` (schema `files`, the volume `shared` that every member reads and writes, and the caller's own `home_<id>`) and gives the caller what they need to reach them. People cannot create, hand over or drop what is in it.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | The catalog, schema and the two volumes, each with its id and full name |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/dav

**WebDAV root of the workspace's files (PROPFIND lists the volumes).**

WebDAV over the files of volumes (proposal 0010), for an editor, `rclone` or a file manager. The first segment of the path names the volume: `shared` (the workspace's shared volume), `home` (the caller's own) or `catalog.schema.volume` (any volume the caller may read). Alongside GET, PUT and DELETE, the same address answers `OPTIONS`, `HEAD`, `PROPFIND` (depth 0 and 1), `MKCOL`, `MOVE` and `COPY` (with `Destination` and `Overwrite`). Only a person's own token is accepted (a job's `jt_` is not). Every call is authorized, limited and audited as the file API is, and what the caller may not see is not found. A folder exists while a file is under it, so `MKCOL` keeps nothing until a file is put inside. Locking is not offered.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/dav/

**WebDAV root of the workspace's files, with the trailing slash clients use.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/dav/{path}

**Read a file over WebDAV (and the other WebDAV methods at this address). Needs READ VOLUME.**

WebDAV over the files of volumes (proposal 0010), for an editor, `rclone` or a file manager. The first segment of the path names the volume: `shared` (the workspace's shared volume), `home` (the caller's own) or `catalog.schema.volume` (any volume the caller may read). Alongside GET, PUT and DELETE, the same address answers `OPTIONS`, `HEAD`, `PROPFIND` (depth 0 and 1), `MKCOL`, `MOVE` and `COPY` (with `Destination` and `Overwrite`). Only a person's own token is accepted (a job's `jt_` is not). Every call is authorized, limited and audited as the file API is, and what the caller may not see is not found. A folder exists while a file is under it, so `MKCOL` keeps nothing until a file is put inside. Locking is not offered.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `207` | The multi-status answer to PROPFIND |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/dav/{path}

**Write a file over WebDAV (the body is its bytes, streamed). Needs WRITE VOLUME.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `201` | Stored |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `413` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/dav/{path}

**Delete a file, or everything under a folder, over WebDAV. Needs WRITE VOLUME.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Deleted |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/compute/targets/{id}/start

**Start serverless compute now (it also starts when a statement arrives). Workspace admins. A machine is started on the machine itself.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `org` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Done |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `503` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/compute/targets/{id}/stop

**Stop serverless compute now (it also stops a minute after its last statement). Workspace admins.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `org` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Done |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `503` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/catalogs/{catalog}/compute

**Which of the workspace's compute may read this catalog. An empty list means any of it.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `catalog` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The compute ids |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/catalogs/{catalog}/compute

**Say which of the workspace's compute may read this catalog (an empty list means any). Needs MANAGE on the catalog.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `catalog` | `path` | Yes | `string` |  |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `204` | Set |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/quota

**The workspace's own cap on queued and running runs (null means none besides the organization's).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | The cap |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/quota

**Set the workspace's cap on queued and running runs, or null to remove it. Account admins.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `204` | Set |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/compute/providers

**The kinds of compute this server can create (a serverless SQL warehouse, a machine of your own) and whether each is available.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/iceberg/v1/config

**The Iceberg REST catalog's configuration. The warehouse is the name of a catalog.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `warehouse` | `query` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces

**List the schemas of a catalog (Iceberg namespaces).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `prefix` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces

**Create a schema. Needs CREATE SCHEMA.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `prefix` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces/{ns}

**Whether a schema is there for the caller.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `prefix` | `path` | Yes | `string` |  |
| `ns` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces/{ns}/tables

**List the tables of a schema.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `prefix` | `path` | Yes | `string` |  |
| `ns` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces/{ns}/tables

**Create an Iceberg table, or stage one (stage-create) for a commit that completes it. Needs CREATE TABLE.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `prefix` | `path` | Yes | `string` |  |
| `ns` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces/{ns}/tables/{t}

**Load a table, with its metadata and credentials for its folder only (read-only unless the caller has MODIFY). Needs SELECT.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `prefix` | `path` | Yes | `string` |  |
| `ns` | `path` | Yes | `string` |  |
| `t` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/iceberg/v1/{prefix}/namespaces/{ns}/tables/{t}

**Commit a change to a table (or finish creating it). Needs MODIFY. A change made on an older version is a 409.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `prefix` | `path` | Yes | `string` |  |
| `ns` | `path` | Yes | `string` |  |
| `t` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/iceberg/v1/{prefix}/transactions/commit

**Commit one table's change, as Iceberg clients send it.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `prefix` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/tables

**Create an Iceberg table from a list of columns. Needs CREATE TABLE.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/tables/{id}/stats

**Per-column counts, nulls and ranges from what the table's files recorded about themselves; no data is read and no compute is used. Needs SELECT.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/tables/{id}/maintenance

**Queue table compaction or snapshot expiry. Needs MODIFY and no applicable row or column rules.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `202` | The queued maintenance run. |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/tables/{id}

**A table's columns and snapshots. Needs only that the caller can see it.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | OK |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/compute/targets

**The compute attached to this workspace, and whether each is answering.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | The targets |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/compute/targets

**Attach compute to this workspace. Workspace admins.**

The answer carries the agent's secret, once. Only a hash of it is kept.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `name` (`string`):
  - `max_memory_mb` (`integer`): Default 2048.
  - `max_cpu_millis` (`integer`): Default 1000.

### Responses

| Status | Description |
|---|---|
| `201` | Attached, with its secret |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/sql/statements

**Run a SQL statement and wait a while for its rows.**

Needs the `sql-access` entitlement and `SELECT` on every table it reads. The statement is parsed first: only one plain query is accepted, and every table must be named `catalog.schema.table`. It comes back finished (200) or still running (202), with the run's id to ask about. When input access cannot be verified the response has result_access=restricted and omits rows and output.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `sql` (`string`):
  - `limit` (`integer`): Rows to return, at most 10000 (default 1000).
  - `target` (`string`):
  - `wait_s` (`integer`): Seconds to wait for the answer, at most 60 (default 30).
  - `export` (`boolean`): Keep the whole result as an Arrow IPC stream file (up to 1 GiB, for 24 hours) in the storage beside the first table the statement reads. The run's own result then has the columns and `export: {rows, bytes}`, no rows. Read it with `GET /runs/{id}/result`. A statement that reads no table cannot be exported.

### Responses

| Status | Description |
|---|---|
| `200` | The finished run, with its rows |
| `202` | Still running |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |
| `429` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/imports

**Bring a file in as a table. A job the server writes runs on the workspace's compute, reads the file (from a volume, or downloaded by the machine from an https address) and writes the table through the catalog. Needs READ on the volume and CREATE TABLE on the schema (MODIFY to append or replace). Answers 202 with the run.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `202` | The run that does the import |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/runs

**The workspace's runs, newest first: your own, or everyone's for a workspace admin.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `kind` | `query` | No | `string` |  |
| `by` | `query` | No | `string` | Only what this person asked for (a workspace admin's narrowing; everyone else is shown their own). |
| `target` | `query` | No | `string` | Only runs on this compute. |
| `state` | `query` | No | `string` | queued, running, succeeded, failed, cancelled or timed_out. |
| `since_ms` | `query` | No | `integer` | Only runs asked for at or after this time. |
| `before_ms` | `query` | No | `integer` | The page cursor: the created_ms of the oldest run of the page before. |
| `limit` | `query` | No | `integer` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The runs, without their rows or output |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/runs

**Run a job: a Python script with read-only inputs and one output volume.**

Needs the `compute-create` entitlement, `SELECT` or `READ VOLUME` on each input and `WRITE VOLUME` on the output.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `title` (`string`):
  - `script` (`string`):
  - `file` (`object`): A .py file in a volume (at most 256 KiB), read when the job is submitted as the person it runs for (needs READ on the volume). The volume is also read in place. Missing, hidden and refused are the same answer.
  - `inputs` (`array`): Table or volume ids, mounted read-only under /inputs/<name>.
  - `reads` (`array`): Volume ids the script reads in place: nothing is downloaded before it starts. Inside, `import loamz` gives `loamz.path(volume name, file)` (an `s3://` address that Polars, DuckDB and pyarrow read by byte range through the machine's storage broker, read-only, only these volumes), `loamz.duckdb()`, `loamz.fs()` and `loamz.fetch(volume name, file)` (one file copied to /tmp). Needs READ on each volume.
  - `python_path` (`array`): Folders of volumes the script imports from (`from common.clean import tidy`), in order. Each is put on `PYTHONPATH` inside the sandbox as `/inputs/<name>/<path>`, before the standard library, and only the files under it are fetched before the script starts (a volume that is also in `inputs` is already there whole). Needs READ on every volume; hidden and refused are the same answer. At most 8 folders, 200 files in all. The run's `spec.python_path` lists `{id, name, path, mounted}` for each.
  - `commit` (`object`): Commit what the script leaves in /workspace/out (`loamz.out(name)`) to the volume, under `threads/<thread>/runs/<run id>/`. Each file is created and never overwritten; folders up to 4 deep, plain names, at most 200 files and 1 GiB, links and other non-regular files are refused. Not a transaction: the run's result lists the files that were committed and the ones that were not, and the run fails if any were not. One such job runs per thread at a time (409 for a second). Needs WRITE on the volume.
  - `output` (`string`): A volume id: what the script leaves in /workspace is saved there under runs/<run id>/. Leave it out when the job only writes tables.
  - `table_writes` (`array`): Tables the script may write, as catalog.schema.table: one that exists (needs MODIFY) or one to create (needs CREATE TABLE on its schema). The sandbox has no network; it reaches the catalog's routes for these tables and storage for their folders through two narrow doors (see proposal 0005). A table with row or column rules cannot be written.
  - `target` (`string`):
  - `memory_mb` (`integer`):
  - `cpu_millis` (`integer`):
  - `timeout_s` (`integer`):

### Responses

| Status | Description |
|---|---|
| `202` | Queued |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |
| `429` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/queries

**Saved queries, newest change first: your own, or everyone's for a workspace admin.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | The saved queries |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/queries

**Save a query (a name and the SQL).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `201` | Saved |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/queries/{id}

**One saved query.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The saved query |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/queries/{id}

**Change a saved query.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `200` | Saved |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/queries/{id}

**Delete a saved query.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Deleted |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/schedules

**List schedules owned by the caller, or all schedules for a workspace admin.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | Schedule metadata. Webhook references and saved definitions are not returned. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/schedules

**Schedule an immutable SQL statement, job, table maintenance action, or file ingest as the current person.**

Give one UTC cron expression or interval_seconds, and exactly one of sql, job, maintenance or ingest. A job has a `script` or a `file` ({volume, path}, a .py file read each time the schedule fires, as its owner). An ingest takes up the new files of a volume folder into a table, each file once (one new file per firing unless max_files says up to 10). webhook_ref is an optional vault reference and is never returned.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `201` | Created schedule: id, name, owner (user:<id>), definition ({kind: sql, sql} | {kind: job, script, file} | {kind: maintenance} | {kind: ingest, ingest}), state, cadence, next_run_ms, created_ms and last_error. Never the webhook reference. |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/schedules/{id}/pause

**Pause a schedule. Its owner or a workspace admin.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Paused |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/schedules/{id}/run

**Fire a schedule now, once. Its owner or a workspace admin.**

Queues one firing as if the schedule were due, without moving its next time; it runs as the schedule's owner, with the owner's current rights. A firing that is already waiting is not doubled.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `202` | Queued; the body names the task. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/schedules/{id}/resume

**Resume a schedule from its next future firing. Its owner or a workspace admin.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Resumed |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/schedules/{id}

**Delete a schedule. Its owner or a workspace admin.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Deleted |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/schedules/{id}/alerts

**List recorded failure alerts for a schedule.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Alert status and timestamps; no webhook destination is included. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/runs/{id}

**One run, with its history and, when authorized, its rows and output.**

When input access cannot be verified, result_access is restricted and results, logs, errors and input metadata are omitted. A directly submitted SQL statement remains visible to its submitter. Full details use result_access=available.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The run with result_access indicating whether output is available. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/volumes/{id}/threads/{thread}

**Delete a thread's files in a volume (`threads/<thread>/`).**

Needs WRITE on the volume. In this order: the thread is closed to new saved results and committed outputs, the job that holds it is cancelled, and its files are deleted. It stays closed for ten minutes (409 for new work) and its files are deleted once more then, so nothing a late machine wrote remains.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |
| `thread` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Deleted |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/mlflow/{path}

**The MLflow tracking address of a workspace (read calls).**

Point the standard `mlflow` client at `<server>/api/v1/workspaces/{ws}/mlflow` (`MLFLOW_TRACKING_URI`) with a Loamz access token (`MLFLOW_TRACKING_TOKEN`). Below it only the requests listed in docs/design/mlflow-contract.md exist, and only those marked as built: experiments (`api/2.0/mlflow/experiments/get`, `get-by-name`), runs (`runs/get`) and `metrics/get-history`, plus `version`, and a run's files (`api/2.0/mlflow-artifacts/artifacts`: list with `?path=`, and `GET` of one file, which is sent as a download; needs SELECT). An experiment is named `catalog.schema.name` and is a catalog object: reading needs SELECT, writing MODIFY, creating CREATE_EXPERIMENT on the schema. Anything else answers 404. Errors are in MLflow's shape (`error_code`, `message`).

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | MLflow's own answer, narrowed to what the caller may see |
| `400` | MLflow error document |
| `401` | MLflow error document |
| `404` | MLflow error document (also for what the caller may not see) |
| `503` | MLflow is not set up or did not answer |

---

## `POST` /api/v1/workspaces/{ws}/mlflow/{path}

**The MLflow tracking address of a workspace (write and search calls).**

As the read calls: `experiments/create`, `search`, `update` (refused), `delete`, `restore`, `set-experiment-tag`, `delete-experiment-tag`; `runs/create`, `search`, `update`, `delete`, `restore`, `log-metric`, `log-parameter`, `log-batch`, `log-inputs`, `set-tag`, `delete-tag`. Searches return only what the caller may see, with no total and no next-page token for experiments. `v1/traces` takes OpenTelemetry spans (`OTEL_EXPORTER_OTLP_ENDPOINT`): `application/x-protobuf`, uncompressed, header `x-mlflow-experiment-id`, needs MODIFY on the experiment, 4 MiB and 10,000 spans at most. A credential anywhere refuses the request; span content is replaced by a note unless the experiment keeps it; each trace belongs to the person who first sent spans for it. The answer is an empty protobuf export response. Traces and evaluation (`mlflow.genai.evaluate` with code scorers): `api/3.0/mlflow/traces` (a trace's record; needs MODIFY on the experiment), `traces/search`, `traces/<id>/assessments` (the scores of an evaluation), `traces/<id>/tags`, `link-to-run` and `delete-traces` name traces only. A trace belongs to the first person who sends spans or a record for its id, and is private to them and to anyone with MANAGE on its experiment; naming another person's trace id answers 404. Evaluation datasets (`api/3.0/mlflow/datasets/…`), registered scorers and outside judges are not served.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `path` | `path` | Yes | `string` |  |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `200` | MLflow's own answer, narrowed to what the caller may see |
| `400` | MLflow error document |
| `401` | MLflow error document |
| `404` | MLflow error document (also for what the caller may not see) |
| `503` | MLflow is not set up or did not answer |

---

## `PUT` /api/v1/workspaces/{ws}/mlflow/{path}

**Upload a file of a run (MLflow artifacts).**

`api/2.0/mlflow-artifacts/artifacts/<experiment>/<run>/artifacts/<path>`: needs MODIFY on the experiment. The body is streamed and its `Content-Length` must be sent and be what arrives (256 MiB a file, 1 GiB and 2,000 files a run). The file is kept in the catalog's own storage under `mlflow/<experiment>/<run>/`.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | MLflow's own answer, or `{}` for a file call |
| `400` | MLflow error document |
| `401` | MLflow error document |
| `404` | MLflow error document (also for what the caller may not see) |
| `413` | A file is larger than a file or a run may be |
| `503` | MLflow is not set up or did not answer |

---

## `PATCH` /api/v1/workspaces/{ws}/mlflow/{path}

**The MLflow tracking address of a workspace (registry updates).**

`registered-models/update`, for registered models and prompts.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `path` | `path` | Yes | `string` |  |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `200` | MLflow's own answer, or `{}` for a file call |
| `400` | MLflow error document |
| `401` | MLflow error document |
| `404` | MLflow error document (also for what the caller may not see) |
| `413` | A file is larger than a file or a run may be |
| `503` | MLflow is not set up or did not answer |

---

## `DELETE` /api/v1/workspaces/{ws}/mlflow/{path}

**Delete a file of a run, or the registry's deletes.**

`api/2.0/mlflow-artifacts/artifacts/<experiment>/<run>/artifacts/<path>` (a file, or a folder and all below it; needs MODIFY), `registered-models/delete`, `model-versions/delete`, `registered-models/alias`.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | MLflow's own answer, or `{}` for a file call |
| `400` | MLflow error document |
| `401` | MLflow error document |
| `404` | MLflow error document (also for what the caller may not see) |
| `413` | A file is larger than a file or a run may be |
| `503` | MLflow is not set up or did not answer |

---

## `GET` /api/v1/workspaces/{ws}/runs/{id}/result

**Get a short-lived address for a run's complete Arrow result.**

Requires current run-detail access. The address expires after a short time and is not included in run views.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The signed address, byte count, format, and expiry time. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/runs/{id}/cancel

**Stop a run: at once if it has not started, otherwise when its compute next checks in.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `202` | Stopping |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/compute/targets/{id}

**Remove compute. What was waiting or running on it fails. Workspace admins.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Removed |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/compute/targets/{id}/secret

**Give the compute a new secret; the agent using the old one is turned away. Workspace admins.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The new secret, once |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---
