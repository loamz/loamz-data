# Superset Ui API

Endpoints under `/api/v1/superset-ui`.

## `GET` /superset-ui/exchange

**Turn a one-time ticket into a session cookie on Superset's own address, and go on to the page.**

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

## `GET` /superset-ui/loamz/sql

**Opens SQL Lab in a new tab with `sql` (and `catalog`, `schema`), on the workspace's database. The console's "Open in SQL".**

### Responses

| Status | Description |
|---|---|
| `303` | To SQL Lab |
| `401` | An RFC 9457 problem document. |

---

## `GET` /superset-ui/loamz/compute

**SQL Lab's compute picker, on Superset's own address and the person's cookie there.**

The workspace's compute (`id`, `name`, `kind`, `up`) and the one this person chose (`chosen`, or null when the workspace picks). Every SQL Lab query and chart of theirs runs on it.

### Responses

| Status | Description |
|---|---|
| `200` | The compute and the choice |
| `401` | An RFC 9457 problem document. |

---

## `PUT` /superset-ui/loamz/compute

**Choose the compute this person's SQL Lab queries and charts run on (`{"compute": id}`, or null to let the workspace pick). Not for viewers.**

### Responses

| Status | Description |
|---|---|
| `204` | Chosen |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /superset-ui/

**Superset's own page, framed by the console.**

Answers only to the cookie `loamz_su`, on the workspace's own site. Superset is given a short token for the person with the dashboards they may see, run and change; its own access manager believes nothing else.

### Responses

| Status | Description |
|---|---|
| `200` | The page |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /superset-ui/{path}

**A page file, or one of the API prefixes the page calls (`ui/`, `api/v2/`); documents, the worker interface and administrative routes are not passed.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Superset's own answer |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /superset-ui/{path}

**A call the framed page makes (starting a run, clearing a task).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Superset's own answer |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /superset-ui/{path}

**A call the framed page makes.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Superset's own answer |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PATCH` /superset-ui/{path}

**A call the framed page makes (pausing a pipeline).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Superset's own answer |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /superset-ui/{path}

**A call the framed page makes.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Superset's own answer |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---
