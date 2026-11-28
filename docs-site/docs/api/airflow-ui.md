# Airflow Ui API

Endpoints under `/api/v1/airflow-ui`.

## `GET` /airflow-ui/exchange

**Turn a one-time ticket into a session cookie on Airflow's own address, and go on to the page.**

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

## `GET` /airflow-ui/

**Airflow's own page, framed by the console.**

Answers only to the cookie `loamz_af`, on the workspace's own site. Airflow is given a short token for the person with the pipelines they may see, run and change; its own access manager believes nothing else.

### Responses

| Status | Description |
|---|---|
| `200` | The page |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `GET` /airflow-ui/{path}

**A page file, or one of the API prefixes the page calls (`ui/`, `api/v2/`); documents, the worker interface and administrative routes are not passed.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Airflow's own answer |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `POST` /airflow-ui/{path}

**A call the framed page makes (starting a run, clearing a task).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Airflow's own answer |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PUT` /airflow-ui/{path}

**A call the framed page makes.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Airflow's own answer |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `PATCH` /airflow-ui/{path}

**A call the framed page makes (pausing a pipeline).**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Airflow's own answer |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---

## `DELETE` /airflow-ui/{path}

**A call the framed page makes.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `path` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | Airflow's own answer |
| `401` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |

---
