# Mlflow Ui API

Endpoints under `/api/v1/mlflow-ui`.

## `GET` /mlflow-ui/exchange

**Turn a one-time ticket into a session cookie on MLflow's own address, and go on to the page.**

Only on `m-<workspace id>.<base>`, and only for a ticket made for that workspace; a ticket is used up by any try. Sets the cookie `loamz_ml` (HttpOnly, Secure, SameSite=Strict, path `/mlflow-ui/`) and redirects to `/mlflow-ui/` (the fragment of the address survives). `dark` (`true` or `false`) starts the page in the console's theme. `quiet` answers 204 with the cookie, for renewing.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `ticket` | `query` | Yes | `string` |  |
| `dark` | `query` | No | `string` |  |
| `quiet` | `query` | No | `string` |  |

### Responses

| Status | Description |
|---|---|
| `204` | Renewed (quiet) |
| `303` | On to the page, with the cookie |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /mlflow-ui/

**MLflow's own page, framed by the console, with its header and sidebar hidden.**

Answers only to the cookie `loamz_ml`, on the workspace's own site (401 without it, 404 on another workspace's site).

### Responses

| Status | Description |
|---|---|
| `200` | The page |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /mlflow-ui/{path}

**A static file of MLflow's page (scripts, styles, fonts, icons), the same for everyone; or one of the page's reads, with the gateway's checks (see POST).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The file |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /mlflow-ui/{path}

**A search or GraphQL query the framed page makes (read-only).**

Answers to the cookie `loamz_ml` like the page. Each call is one of the gateway's own operations, with its checks and its names, or an empty list for what is not governed yet. GraphQL is answered only for the two queries the page sends, word for word, for an experiment or run the person may see. Every operation that writes is 404 here. MLflow's gateway is ours: the one POST it serves is MLflow's Playground sending a message to `gateway/mlflow/v1/chat/completions` (`{model, messages}`, `model` the endpoint's name), which takes the same path as `POST /api/v1/workspaces/{ws}/gateway/v1/chat/completions` (use of the endpoint, budgets: 429, as the person, counted in the usage). Any other call about `gateway` is 404, and `GET ajax-api/3.0/mlflow/gateway/endpoints/list` lists only the chat endpoints the person may use.

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The answer, in MLflow's own shape |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /mlflow-ui/{path}

**An edit the framed page makes. Only where MLflow runs with its own access control; otherwise 404.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The answer, in MLflow's own shape |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PATCH` /mlflow-ui/{path}

**An edit the framed page makes. Only where MLflow runs with its own access control; otherwise 404.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The answer, in MLflow's own shape |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /mlflow-ui/{path}

**A delete the framed page makes. Only where MLflow runs with its own access control; otherwise 404.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | The answer, in MLflow's own shape |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---
