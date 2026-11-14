# Platform API

Endpoints under `/api/v1/platform`.

## `PUT` /api/v1/platform/orgs/{org}/suspension

**Suspend or resume an organization. Platform admins only.**

### Parameters

| Name | In | Required | Type | Description |
|---|---|---|---|---|
| `org` | `path` | Yes | `string` |  |

### Request Body

- **Content-Type**: `application/json` (`object`)

### Responses

| Status | Description |
|---|---|
| `204` | Updated |
| `400` | An RFC 9457 problem document. |
| `404` | An RFC 9457 problem document. |
| `503` | An RFC 9457 problem document. |

---
