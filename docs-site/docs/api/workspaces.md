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

## `GET` /api/v1/workspaces/{ws}/knowledge/{id}

**Read a knowledge base and its index state**

Requires SELECT. Returns the description, the strategies, the state (not_indexed, indexing, ready, failed), document and chunk counts, when it was last indexed and its newest run. The full definition, with its sources, is returned only to a caller who may MODIFY the knowledge base. A definition has description, sources, strategies, refresh and embedding. `refresh` has a `mode` of `manual` (indexed when a person asks) or `on_change` (the server looks at the sources every 15 minutes, as the knowledge base's owner with the owner's current rights, and queues an index when a volume's files changed by content hash or a table got a new version; at most two such indexes an hour, and none while one is running). The answer also has `refresh.mode`, and for those who may MODIFY, `refresh.checked_ms` and `refresh.note` (why the last look did not index, empty when all is well). `last_run` has `automatic`, and `left_out_count` and `left_out` (the first 50 files the index did not take, each with its path and a plain reason such as not a kind of file that is read, protected by a password, no text to read, too large, or could not be read). A knowledge base is `ready` with those files named, never silently without them. Markdown, HTML, text, PDF and Word (.docx) files are read. The `embedding` field names a gateway endpoint of kind embedding and is required with (only with) a hybrid strategy; a graph strategy has kind graph and an `extractor` naming a chat endpoint. The endpoints must exist and be usable by the creator.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Knowledge base metadata |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/knowledge/{id}/index

**Queue a knowledge-base index run**

Requires MODIFY on the knowledge base and current READ_VOLUME or SELECT on each source. The extraction job runs as the caller with only its declared inputs and writes JSONL output; the server embeds and persists it after success.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `202` | The queued indexing run |
| `400` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/knowledge/{id}/search

**Search a knowledge base**

Requires SELECT on the knowledge base. Every result is filtered by current READ_VOLUME or SELECT on its source before scoring, ordering and limiting.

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
| `200` | Visible results and the search trace id |
| `400` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/knowledge/{id}/outline

**List a knowledge base's visible outline**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |
| `path` | `query` | No | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Outline nodes whose sources are currently visible |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/knowledge/{id}/section

**Read one section of a knowledge base**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |
| `path` | `query` | Yes | `string` |  |
| `node_id` | `query` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The section |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/pipelines/{id}

**A pipeline's definition**

Needs SELECT on the pipeline. A pipeline is made with `POST /securables` (kind `pipeline`, a `definition`); its steps and dependencies are data, and Airflow runs them (proposal 0014). The answer has `state` (`starting`, `active` or `paused`).

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The pipeline and its definition |
| `404` | No such pipeline |

---

## `PUT` /api/v1/workspaces/{ws}/pipelines/{id}

**Replace a pipeline's definition**

Needs MODIFY. The definition is checked against the published limits (50 steps, 200 dependencies, no cycles, five-field cron) and Airflow's file is written again.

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
| `200` | Saved |
| `400` | The definition is not valid |
| `404` | No such pipeline |

---

## `DELETE` /api/v1/workspaces/{ws}/pipelines/{id}

**Delete a pipeline and erase its Airflow history**

Needs MANAGE or MODIFY. Removes the pipeline definition, deletes its Airflow file, and erases its DAG run history in Airflow.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Deleted |
| `404` | No such pipeline |

---

## `POST` /api/v1/workspaces/{ws}/gateway/v1/chat/completions

**Call a chat model through the AI gateway, as the caller**

OpenAI shape in and out (`stream: true` streams). `model` is the endpoint's name. The caller must be a workspace admin or have been given access to the endpoint; anyone else gets 404. The call is made to MLflow as the person, which holds them to its own roles and traces the call.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | Done |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/gateway/v1/embeddings

**Embed text through an AI gateway endpoint, as the caller**

`{model: <endpoint name>, input: [...]}`; same access rules as chat.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | Done |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/gateway/v1/models

**The endpoints the caller may use**

`{object: list, data: [{id, provider, model, kind, budget_left_usd}]}`.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | Done |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/gateway/endpoints

**Endpoints (admins: all; members: the ones they may use)**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | Done |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/gateway/endpoints

**Create an endpoint (workspace admins)**

`{name, description?, kind: chat|embedding, models: [{provider, model, secret, weight?, fallback_order?}]}`. The named provider keys must exist. A refusal leaves nothing behind in MLflow.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `201` | Done |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/gateway/endpoints/{id}

**Delete an endpoint with its model definitions and access (workspace admins)**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Done |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/gateway/endpoints/{id}/access

**Who may use an endpoint (workspace admins)**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Done |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/gateway/endpoints/{id}/access

**Replace who may use an endpoint (workspace admins)**

`{principals: [{principal: user:<id>|group:<name>, can: use}]}`, at most 200. Synced to MLflow as USE on the endpoint's generated id.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Done |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/gateway/secrets

**Provider keys by name (workspace admins); never their values**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | Done |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/gateway/secrets

**Store a provider key (workspace admins)**

`{name, provider, api_key, api_base?}`; the key is write-only and encrypted by MLflow with the passphrase from OpenBao. Answers 503 until `LOAMZ_DATA_GATEWAY_KEK_REF` is set. `api_base` must be https.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `201` | Done |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/gateway/secrets/{name}

**Change a provider key or its address (workspace admins)**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `name` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Done |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/gateway/secrets/{name}

**Delete a provider key (workspace admins); 409 while an endpoint uses it**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `name` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Done |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/gateway/usage

**Gateway usage by person, endpoint or day**

Query `by` (person, endpoint, day), `since_ms`, `until_ms` (default the last 30 days). Workspace admins see everyone's; a member sees only their own. Counted once per call from MLflow's traces; cost is estimated from token counts with a price table (0 for a model with no price).

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | Done |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/gateway/traces

**The newest gateway calls**

Query `endpoint`, `person` (admins only), `limit` (up to 200). Admins see everyone's; a member only their own.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | Done |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/gateway/budgets

**Budgets with what each has spent (workspace admins)**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | Done |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/gateway/budgets

**Create a budget, or replace it when `id` is given (workspace admins)**

`{id?, scope: workspace|person|endpoint, target (user:<id> or an endpoint id), amount_usd, period: day|week|month, action: alert|reject}`. Spend is what the rollup counted, so it can lag about half a minute; `reject` answers 429 once the window's spend reaches the amount.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `201` | Done |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/gateway/budgets/{id}

**Delete a budget (workspace admins)**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Done |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/superset-ui/session

**Ask for a one-time ticket to open Superset's own screens (dashboards) in the workspace.**

The caller must be a person in the workspace. Answers `ticket` (works once, for a minute), `expires_ms` and `url`. The console hands the ticket to Superset's own address (`s-<workspace id>.<base>`), which turns it into the cookie `loamz_su` there (`GET /superset-ui/exchange`).

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | The ticket |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/superset-ui/session

**End all of the caller's sessions for Superset's screens here (sign-out).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `204` | Ended |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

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

## `POST` /api/v1/workspaces/{ws}/mlflow-ui/sync

**Bring MLflow's roles for the caller in step with what the catalog says they may do (native mode; nothing to do otherwise).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `204` | Done |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/mlflow-ui/session

**Ask for a one-time ticket to open MLflow's own screens in the workspace.**

The caller must be a person in the workspace (not an editor, a job, a service or an agent). Answers `ticket` (works once, for a minute), `expires_ms` (when the session it opens will end, twelve hours on) and `url`. The console hands the ticket to MLflow's own address (`m-<workspace id>.<base>`, a different origin from the console's, so MLflow's scripts cannot read the console's sign-in), which turns it into the cookie `loamz_ml` there (`GET /mlflow-ui/exchange`). Brings MLflow's roles for the caller in step with the catalog.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | The session, and the cookie |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/mlflow-ui/session

**End all of the caller's sessions for MLflow's screens here (sign-out). Fine when there are none.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `204` | Ended |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/run-secrets

**The names of the workspace's secrets for jobs (never values). Members.**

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

## `PUT` /api/v1/workspaces/{ws}/run-secrets/{name}

**Save or replace a secret for jobs (body `value`). Workspace admins, in their own session.**

Write-only. A job that names it in `secrets` is handed the value as the environment variable `LOAMZ_SECRET_<NAME>` when it starts, and the machine scrubs the value from the output it reports. The value is in the vault, never in a run's record.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `name` | `path` | Yes | `string` | A secret's name, lower-case words, digits and underscores. |

### Responses

| Status | Description |
|---|---|
| `204` | Saved |
| `400` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/run-secrets/{name}

**Remove a secret. Workspace admins, in their own session.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `name` | `path` | Yes | `string` | A secret's name, lower-case words, digits and underscores. |

### Responses

| Status | Description |
|---|---|
| `204` | Removed |
| `403` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/git-credentials

**The caller's saved git sign-ins in the workspace (hosts and user names, never tokens), and the hosts that are allowed.**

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

## `PUT` /api/v1/workspaces/{ws}/git-credentials/{host}

**Save or replace the caller's token for a git host (body `username`, `token`).**

Only a person's own session can do this, never their editor. The token goes to the vault; the database keeps only where it is.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `host` | `path` | Yes | `string` | A git host the workspace allows, such as `github.com`. |

### Responses

| Status | Description |
|---|---|
| `204` | Saved |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/git-credentials/{host}

**Remove the caller's token for a git host.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `host` | `path` | Yes | `string` | A git host the workspace allows, such as `github.com`. |

### Responses

| Status | Description |
|---|---|
| `204` | Removed |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/git-credentials/{host}/secret

**The user name and token git needs for a host, for the caller's own editor (`git-credential-loamz`).**

Audited every time. Only the person's editor token (or the person) gets an answer; an agent or a job acting for them does not.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `host` | `path` | Yes | `string` | A git host the workspace allows, such as `github.com`. |

### Responses

| Status | Description |
|---|---|
| `200` | The user name and the token |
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

**Assign a person, group or service principal a role (`viewer`, `analyst`, `user` or `admin`), or change their role. A viewer sees dashboards only; an analyst adds the catalog and SQL; the other places are closed to them (404).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `principal` (`string`):
  - `role` (`any`): Which places of the workspace the principal may use. viewer: dashboards only, read only. analyst: also the catalog (reading), SQL and saved queries. user: everything but administering the workspace. admin: everything. What they may do to data is still the grants', and what they may start the entitlements'.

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

**Create a catalog, schema, table, volume, view, function, serving endpoint, feature view or knowledge base. Needs the matching CREATE privilege on the parent (CREATE CATALOG on the metastore). The creator owns it.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `kind` (`any`):
  - `definition` (`any`): Required for functions, serving endpoints and feature views.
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

## `GET` /api/v1/workspaces/{ws}/events

**What happened in the workspace (a run finished or failed, a table was committed, a file arrived), oldest first, for what reacts to it. Only what the caller may see; never the caller's own actions. `latest=true` answers the cursor of now.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `after` | `query` | No | `string` | The `next` cursor of an earlier answer. |
| `kinds` | `query` | No | `string` | Comma separated, from run.succeeded, run.failed, table.committed, file.arrived. |
| `limit` | `query` | No | `integer` |  |
| `latest` | `query` | No | `boolean` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The events and the next cursor |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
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

## `GET` /api/v1/workspaces/{ws}/connections

**List external database connections in the workspace (admins see details without passwords; members see names and kinds).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `200` | List of connections. |

---

## `POST` /api/v1/workspaces/{ws}/connections

**Create an external database connection (admin only). Stores the password in OpenBao by reference.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `201` | Connection created. |
| `400` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/connections/{name}

**Get an external database connection (admin only; never returns password).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `name` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Connection record. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/connections/{name}

**Update an external database connection or rotate its password (admin only).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `name` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Connection updated. |
| `400` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/connections/{name}

**Delete an external database connection and its OpenBao secret (admin only).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `name` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Connection deleted. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/connections/{name}/grants

**List USE_CONNECTION grants on a connection (admin only).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `name` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | List of grants. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/connections/{name}/grants

**Grant or revoke USE_CONNECTION on a connection for a principal (admin only).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `name` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Grant updated. |
| `400` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/connections/{name}/test

**Test an external database connection by running SELECT 1 through the runner's egress door (admin only).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |
| `name` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Test result with server version and discovered tables. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/ingest

**Ingest tables or query results from an external connection into an Iceberg table using dlt. Answers 202 with the run.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` | A workspace id. |

### Responses

| Status | Description |
|---|---|
| `202` | Ingestion run queued. |
| `400` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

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

Point the standard `mlflow` client at `<server>/api/v1/workspaces/{ws}/mlflow` (`MLFLOW_TRACKING_URI`) with a Loamz access token (`MLFLOW_TRACKING_TOKEN`). Below it only the requests listed in docs/design/mlflow-contract.md exist, and only those marked as built: experiments (`api/2.0/mlflow/experiments/get`, `get-by-name`), runs (`runs/get`) and `metrics/get-history`, plus `version`, and a run's, trace's or logged model's files (`api/2.0/mlflow-artifacts/artifacts`: list with `?path=`, and `GET` of one file, which is sent as a download; needs SELECT). A logged model (`api/2.0/mlflow/logged-models/m-…`, MLflow 3's `log_model`) is read with SELECT on its experiment, its files at `<experiment>/models/<m-id>/artifacts/<path>`; `logged-models/<id>/artifacts/directories` lists them, `model-versions/get-download-uri` answers `models:/<m-id>` for a model's version. An experiment is named `catalog.schema.name` and is a catalog object: reading needs SELECT, writing MODIFY, creating CREATE_EXPERIMENT on the schema. Anything else answers 404. Errors are in MLflow's shape (`error_code`, `message`).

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

As the read calls: `experiments/create`, `search`, `update` (refused), `delete`, `restore`, `set-experiment-tag`, `delete-experiment-tag`; `runs/create`, `search`, `update`, `delete`, `restore`, `log-metric`, `log-parameter`, `log-batch`, `log-inputs`, `set-tag`, `delete-tag`, `outputs`; logged models: `logged-models` (create: needs MODIFY on the experiment, and a `source_run_id` must be a run of it), `logged-models/search` (only the experiments named, every one readable), `logged-models/<id>/params`; `model-versions/create` for a registered model takes only a logged model that was finalized READY and that the caller may read (its `model_id`, or a `source` of `models:/<m-id>`): the source that is kept is written by the server, never the client's. Searches return only what the caller may see, with no total and no next-page token for experiments. `v1/traces` takes OpenTelemetry spans (`OTEL_EXPORTER_OTLP_ENDPOINT`): `application/x-protobuf`, uncompressed, header `x-mlflow-experiment-id`, needs MODIFY on the experiment, 4 MiB and 10,000 spans at most. A credential anywhere refuses the request; span content is replaced by a note unless the experiment keeps it; each trace belongs to the person who first sent spans for it. The answer is an empty protobuf export response. Traces and evaluation (`mlflow.genai.evaluate` with code scorers): `api/3.0/mlflow/traces` (a trace's record; needs MODIFY on the experiment), `traces/search`, `traces/<id>/assessments` (the scores of an evaluation), `traces/<id>/tags`, `link-to-run` and `delete-traces` name traces only. A trace belongs to the first person who sends spans or a record for its id, and is private to them and to anyone with MANAGE on its experiment; naming another person's trace id answers 404. Evaluation datasets (`api/3.0/mlflow/datasets/…`), registered scorers and outside judges are not served.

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

`registered-models/update`, for registered models and prompts; `logged-models/<id>` (finalize: `status` READY or failed; READY needs the `MLmodel` file and no file arriving, and from then the model's files do not change) and `logged-models/<id>/tags`.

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

`api/2.0/mlflow-artifacts/artifacts/<experiment>/<run>/artifacts/<path>` (a file, or a folder and all below it; needs MODIFY; not a logged model's single file), `logged-models/<id>` (needs MODIFY; only a model that is not READY: a finished one goes with its experiment) and `logged-models/<id>/tags/<key>`, `registered-models/delete`, `model-versions/delete`, `registered-models/alias`.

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

## `GET` /api/v1/workspaces/{ws}/pipelines

**List pipelines in a workspace with their overview status**

Each item has `state`: `starting` (made, and Airflow has not read its file yet: a few seconds), `active` or `paused`; `paused` stays as a boolean. `tags` are the definition's labels (at most 10, each 1 to 40 of a-z, 0-9, `-_.:`); `failed_runs_24h` counts its runs that failed in the last 24 hours; `recent_runs` is the states of its newest five runs, newest first (`success`, `failed`, `running`, `queued`), for the dots. `?state=` takes `starting`, `active`, `paused` or a last run state. A pipeline is active from the moment it is made. The answer also has `summary` over every pipeline the caller can see, whatever the filters: `total`, `paused`, `starting`, `running` (newest run running or queued), `failed_pipelines_24h` and `failed_runs_24h` (runs that failed in the last 24 hours).

### Responses

| Status | Description |
|---|---|
| `200` | Pipelines list |

---

## `GET` /api/v1/workspaces/{ws}/pipelines/{id}/runs

**List runs of a pipeline with step details**

### Responses

| Status | Description |
|---|---|
| `200` | Pipeline runs |

---

## `POST` /api/v1/workspaces/{ws}/pipelines/{id}/runs

**Trigger a pipeline run**

Needs EXECUTE. The body may give `params` (`{"params": {"day": "2026-11-28"}}`); every parameter without a default must be given, and values are checked against their types (400 says which). Runs started this way have trigger `api`.

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `202` | Run triggered |
| `400` | A parameter is missing |
| `409` | The pipeline is paused, or is starting (Airflow has not read it yet; try again in a few seconds). The `detail` says which. |

---

## `POST` /api/v1/workspaces/{ws}/pipelines/{id}/backfills

**Run a scheduled pipeline for past periods**

Needs EXECUTE. One run for each period the schedule would have run between `from` and `to` (at most 100 runs); the runs show with trigger `backfill`. A pipeline with no schedule has no periods: 409.

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `200` | With dry_run: {runs} |
| `202` | The backfill is started: {id, runs} |
| `400` | The range or a parameter is not valid |
| `404` | No such pipeline |
| `409` | The pipeline has no schedule |

---

## `POST` /api/v1/workspaces/{ws}/pipelines/{id}/runs/{run}/cancel

**Cancel a pipeline run**

### Responses

| Status | Description |
|---|---|
| `204` | Run cancelled |

---

## `POST` /api/v1/workspaces/{ws}/pipelines/{id}/runs/{run}/steps/{step}/retry

**Retry a pipeline step**

### Responses

| Status | Description |
|---|---|
| `204` | Step retried |

---

## `PUT` /api/v1/workspaces/{ws}/pipelines/{id}/pause

**Pause a pipeline**

### Responses

| Status | Description |
|---|---|
| `204` | Pipeline paused |

---

## `PUT` /api/v1/workspaces/{ws}/pipelines/{id}/resume

**Resume a pipeline**

### Responses

| Status | Description |
|---|---|
| `204` | Pipeline resumed |

---

## `GET` /api/v1/workspaces/{ws}/tables/{id}/quality

**Quality checks that name this table with their latest result and history**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Quality checks and run history |
| `404` | Not found |

---

## `GET` /api/v1/workspaces/{ws}/securables/{id}/lineage

**Lineage graph of a securable**

Returns where a securable comes from and goes to. Nodes the caller may not BROWSE are omitted with their edges.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |
| `direction` | `query` | No | `string` |  |
| `depth` | `query` | No | `integer` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Lineage graph |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/alerts

**Alerts visible to the caller (their own, or shared, or all for workspace admins). What an alert asks and answers (`sql`, `condition`, `last_*`) is left out, and `redacted` is true, unless the caller owns it or may read every table it asks now; `notify` is the owner's alone.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Alerts list |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/alerts

**Create an alert on a query.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `201` | Created |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `403` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/alerts/{id}

**One alert.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The alert |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/alerts/{id}

**Update an alert.**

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
| `200` | Updated |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /api/v1/workspaces/{ws}/alerts/{id}

**Delete an alert.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Deleted |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/alerts/{id}/check

**Check an alert now. Its owner only (it runs with the owner's data rights).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Checked |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/alerts/{id}/pause

**Pause an alert.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Paused |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /api/v1/workspaces/{ws}/alerts/{id}/resume

**Resume an alert. Its owner only; an admin may pause or delete.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Resumed |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/alerts/{id}/history

**History of check runs for an alert.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ws` | `path` | Yes | `string` |  |
| `id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Alert check history |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/workspaces/{ws}/features

**List the feature views the caller has SELECT on.**

### Responses

| Status | Description |
|---|---|
| `200` | Visible views: id, name, definition (the connection name only with MODIFY), last_materialized_ms |

---

## `GET` /api/v1/workspaces/{ws}/features/{id}

**Read a feature view and how much its online store holds. Requires SELECT.**

store.state is none (not online), ready (entities and written_ms say what it holds) or unreachable.

### Responses

| Status | Description |
|---|---|
| `200` | The view |
| `404` | Not found |

---

## `PUT` /api/v1/workspaces/{ws}/features/{id}

**Replace a feature view's definition. Requires MODIFY, and SELECT on the source table.**

Values already in the online store are removed when the keys, the connection or online change, so nothing stale is served.

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `entities` (`array`):
  - `source` (`string`): The table
  - `timestamp` (`string`): The source column that says when each row's values were true.
  - `features` (`array`):
  - `ttl_hours` (`integer`):
  - `online` (`boolean`):
  - `connection` (`string`): The workspace connection (PostgreSQL) that holds the online values. Needed when online.

### Responses

| Status | Description |
|---|---|
| `204` | Definition replaced |
| `400` | Invalid definition |
| `404` | Not found |

---

## `GET` /api/v1/workspaces/{ws}/features/{id}/runs

**The jobs that materialized or read a feature view, newest first. Requires SELECT.**

### Responses

| Status | Description |
|---|---|
| `200` | run_id, op (materialize or historical), state, times and rows |
| `404` | Not found |

---

## `POST` /api/v1/workspaces/{ws}/features/{id}/materialize

**Write a view's newest values to its online store. Requires MODIFY on the view, SELECT on its source and USE_CONNECTION.**

Queues a job as the caller that Feast runs in a sandbox; it reads the source table and writes the connection's PostgreSQL database through the egress door. Checked again when the job is leased.

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `202` | The run |
| `400` | The view is not online |
| `404` | Not found |
| `503` | The online store cannot be reached |

---

## `POST` /api/v1/workspaces/{ws}/features/historical

**Join each row of a table to feature views as they were at the row's time (a point-in-time join).**

Queues a job as the caller that Feast runs in a sandbox and that creates the output table. Needs SELECT on the entity table, on every view and on every view's source table, and CREATE TABLE on the output's schema. No value that is later than a row's timestamp ever joins to it.

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `202` | The run |
| `400` | An RFC 9457 problem document. |
| `404` | A table or view is not found |
| `409` | The output table exists |

---

## `POST` /api/v1/workspaces/{ws}/features/online

**Read the newest values of some entities from views' online stores. Requires SELECT on each view.**

Each answered row has the entity keys as given and one `<view>.<feature>` value per feature (null when nothing is stored, or the value is older than the view's ttl). Up to 8 views and 500 entities. 503 when a view has no online store.

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `200` | One row per entity |
| `400` | An RFC 9457 problem document. |
| `404` | A view is not found |
| `503` | The view has no online store |

---

## `GET` /api/v1/workspaces/{ws}/serving

**List endpoints the caller has SELECT on.**

### Responses

| Status | Description |
|---|---|
| `200` | Visible endpoints and their current state |

---

## `GET` /api/v1/workspaces/{ws}/serving/{id}

**Read a serving endpoint definition and current state. Requires SELECT.**

last_request_ms is the latest call time. requests_24h and errors_24h cover the previous 24 hours. p50_ms and p95_ms are nearest-rank latencies over completed calls in that window. Time and latency fields are null when unavailable. served_version is the model version the current run loaded (an alias is fixed to one version at the run's first request for files), null until then.

### Responses

| Status | Description |
|---|---|
| `200` | Endpoint id, name, definition and current state (stopped, starting, ready or failed) |
| `404` | Endpoint not found |

---

## `PUT` /api/v1/workspaces/{ws}/serving/{id}

**Replace a stopped serving endpoint definition. Requires MODIFY.**

Only the owner can change the model reference or environment.

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `model` (`string`): Catalog, schema and registered model separated by dots.
  - `version` (`string`):
  - `alias` (`string`):
  - `compute` (`string`):
  - `memory_mb` (`integer`):
  - `cpu_millis` (`integer`):
  - `idle_minutes` (`integer`):
  - `min_instances` (`integer`):
  - `env` (`object`): Workspace secret names keyed by their LOAMZ_SECRET_ environment names.
  - `feature_views` (`array`): Feature views (catalog.schema.name) the model reads. Only the owner changes it; starting needs the owner's SELECT on each and records view to endpoint in lineage.

### Responses

| Status | Description |
|---|---|
| `204` | Definition replaced |
| `400` | Invalid definition |
| `404` | Endpoint not found |

---

## `POST` /api/v1/workspaces/{ws}/serving/{id}/start

**Start a serving run on workspace compute. Requires MODIFY.**

### Responses

| Status | Description |
|---|---|
| `200` | Endpoint id and current state |
| `404` | Endpoint or model unavailable to the caller or owner |
| `409` | Endpoint is stopping or no eligible compute is available |
| `429` | Active run limit reached |

---

## `POST` /api/v1/workspaces/{ws}/serving/{id}/stop

**Cancel the current serving run. Requires MODIFY.**

### Responses

| Status | Description |
|---|---|
| `200` | Endpoint id and current state |
| `404` | Endpoint not found |

---

## `GET` /api/v1/workspaces/{ws}/serving/{id}/logs

**Read the tail of the current serve run's recorded stdout.**

Requires the endpoint owner to retain access to the run's model.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `tail` | `query` | No | `integer` | Number of lines, capped at 200. Lines are returned oldest first. |

### Responses

| Status | Description |
|---|---|
| `200` | The requested log lines, or an empty list when no stdout is available. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/workspaces/{ws}/serving/{id}/invocations

**Score one request through a serving endpoint. Requires EXECUTE.**

Accepts a JSON object up to 4 MiB. Wakes a stopped endpoint as its owner and waits up to 60 seconds. Each endpoint admits eight calls at once.

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `400` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `413` | An RFC 9457 problem document. |
| `429` | An RFC 9457 problem document. |
| `503` | An RFC 9457 problem document. |
| `504` | An RFC 9457 problem document. |
| `default` | The model server's status and JSON body (up to 4 MiB). |

---

## `GET` /api/v1/workspaces/{ws}/mcp

**Standalone SSE streams are unavailable.**

### Responses

| Status | Description |
|---|---|
| `405` | Use POST to send MCP messages |

---

## `POST` /api/v1/workspaces/{ws}/mcp

**Send an MCP Streamable HTTP request with a Loamz bearer token.**

The legacy initialize handshake creates an MCP session. Subsequent requests send the returned Mcp-Session-Id using the same workspace and caller. The body limit is 128 KiB, with a 64 KiB tool argument limit and 256 KiB result limit. Tool failures are JSON-RPC tool results.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `Mcp-Session-Id` | `header` | No | `string` |  |
| `MCP-Protocol-Version` | `header` | No | `string` |  |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `200` | An MCP JSON-RPC result. |
| `202` | Notification accepted |
| `401` | An RFC 9457 problem document. |
| `403` | The HTTP Origin or Host is refused |
| `404` | Workspace or session not found |
| `413` | The MCP request body exceeds the limit |

---

## `DELETE` /api/v1/workspaces/{ws}/mcp

**Close your MCP session.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `Mcp-Session-Id` | `header` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `202` | Session closed |
| `404` | Workspace or session not found |

---
