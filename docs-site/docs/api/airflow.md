# Airflow API

Endpoints under `/api/v1/airflow`.

## `POST` /api/v1/airflow/steps

**Run one step of a pipeline (Airflow's operator only)**

Asked with the operator's own key, never a person's token. The step runs as the pipeline's owner with their rights now; the same `run_key` returns the run made the first time.

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `200` | The run made for the step |
| `401` | Not the operator's key |
| `404` | No such pipeline or step |

---

## `GET` /api/v1/airflow/steps/{run_id}

**How a step's run is doing (Airflow's operator only)**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `run_id` | `path` | Yes | `string` |  |

### Responses

| Status | Description |
|---|---|
| `200` | State |
| `401` | Not the operator's key |
| `404` | Not a run a step made |

---
