# Agent API

Endpoints under `/api/v1/agent`.

## `POST` /api/v1/agent/lease

**An agent asks for its next piece of work.**

Waits up to 20 seconds (or `wait_s`, at most 25) for work. The answer carries a run and the token that run's files are read and written with: the person it runs for, narrowed to the tables and volumes it declared, for this workspace only, and dead when the run ends.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `wait_s` | `query` | No | `integer` |  |

### Responses

| Status | Description |
|---|---|
| `200` | A run and its token |
| `204` | Nothing is waiting |
| `401` | An RFC 9457 problem document. |

---

## `POST` /api/v1/agent/runs/{id}/heartbeat

**An agent says it is still working on a run, and hears whether it was cancelled.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `id` | `path` | Yes | `string` |  |
| `ready` | `query` | No | `boolean` | For a serve run, set true once the local model server is accepting requests. |

### Responses

| Status | Description |
|---|---|
| `200` | `cancel` says whether to stop |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/agent/runs/{id}/complete

**An agent says how a run ended, with its rows or output.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `id` | `path` | Yes | `string` |  |

### Request Body

- **Content-Type**: `application/json` (`object`)

  **Fields:**

  - `state` (`any`):
  - `exit_code` (`integer`):
  - `stdout` (`string`):
  - `stderr` (`string`):
  - `result` (`string`): A statement's rows, as JSON text.
  - `error` (`string`):

### Responses

| Status | Description |
|---|---|
| `204` | Recorded |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `409` | An RFC 9457 problem document. |

---

## `POST` /api/v1/agent/serve/{run}/next

**Claim one request for this agent's ready serving run.**

Polls for at most 20 seconds. Claimed work is not given out twice.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `wait_s` | `query` | No | `integer` |  |

### Responses

| Status | Description |
|---|---|
| `200` | A request to score. |
| `204` | No request is waiting |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/agent/serve/{run}/files

**List the files of the model this agent's serving run loads.**

Only with the agent's own secret, for its own live serve run (leased, not ended), and while the endpoint's owner may read the registered model. The version is fixed at the first call (an alias becomes a version and the run keeps it), so every file comes from one version. Anything else answers 404.

### Responses

| Status | Description |
|---|---|
| `200` | The version, the logged model it is, and its files. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /api/v1/agent/serve/{run}/files/{path}

**One file of the model this agent's serving run loads.**

The bytes of a file from the list, as a download. Each read is in the audit log (`serving.model.read`). Anything else answers 404.

### Responses

| Status | Description |
|---|---|
| `200` | The file |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /api/v1/agent/serve/{run}/respond/{id}

**Answer one claimed, unexpired request for this agent's serving run.**

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `204` | Response accepted |
| `400` | An RFC 9457 problem document. |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `413` | An RFC 9457 problem document. |

---
