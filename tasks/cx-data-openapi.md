# Brief for Codex: move Data's API document to handler annotations

Owner decision (2026-11-29): the REST API is the product surface and the SDKs (Python, Rust) are generated from it, so the document must be complete and made from the code. Today `specs/data/v1/openapi.yaml` is hand-written: 216 calls, no operation ids, no tags, and about 12 answers with a schema. The foundation is in (commit "data: the API document is made from handler annotations"); **Organizations (`governance/orgs/api.rs`) is the finished pattern: read it first, copy it exactly.**

## What one area's move looks like
1. In the area's `api.rs` (or `door.rs`/`overview.rs` etc.), replace each `Json<Value>` answer with a `#[derive(Serialize, ToSchema)]` struct that **serializes to exactly the same JSON** (same names, `null` for a missing optional, same nesting). Put these view structs in `api.rs`, not in `model.rs` unless the model type already serializes that way (then derive `ToSchema` on it; `model.rs` stays pure, and `tests/layering.rs` checks).
2. Request bodies: `#[derive(Deserialize, ToSchema)]` and `request_body = Type`. Name the struct as the hand-written schema was named when it exists (`NewOrganization`, `Entitle`, ...), so the SDKs keep sensible names.
3. Annotate every handler with `#[utoipa::path(method, path = "...", operation_id = "<area>_<verb>", tag = "<area>", params(...), request_body = ..., summary = ..., responses(...))]`. Keep the summary and description text of the hand-written operation (move it, do not lose it). `operation_id` is unique, lower snake case (`catalogs_create_securable`); `tag` is the area in plain words (`organizations`, `catalogs`, `tables`).
4. Path parameters: an `IntoParams` struct per shape (`OrgPath` in orgs), or inline `("name" = String, Path, description = "...")`. Query parameters: `IntoParams` with `parameter_in = Query`. Headers (`If-Match`, `X-Loamz-Catalogs`) are parameters too.
5. Answers: the success answer with `body = Type` (or none for 204), plus `Signed` (401, 404) and, where the call can answer 400 and 403, `Changes`; other statuses (409, 412, 413, 429, 503...) listed with `body = Problem, content_type = "application/problem+json"`. A public route says `security(())`.
6. At the bottom of the file: `#[derive(OpenApi)] #[openapi(paths(...), components(schemas(...)))] pub struct Doc;` and add `doc.merge(<area>::api::Doc::openapi());` in `generated()` of `server/server/src/openapi.rs`.
7. Run `cargo build -p loamz-data-server && target/debug/loamz-data openapi > specs/data/v1/openapi.yaml`, then lower `NOT_MOVED_YET` in `server/server/tests/it/openapi.rs` to the number the test asks for.

## Rules
- **No change of behaviour or of the JSON on the wire.** The existing integration tests are the guard; run the area's module on SQLite (`cargo test --test it -- <module>::`) and, with Postgres up, with `--include-ignored`.
- A route that is not part of the public API (the doors to MLflow, Airflow's removed door, Superset, WebDAV, byte streams, the compute agent protocol under `/api/v1/agent/...` if it is not for SDK users) is marked in the committed document with `x-internal: true` on its operation instead of being annotated; `tests/it/openapi.rs` does not count it. Say in the handoff which ones and why.
- Bodies that are really free-form (a feature definition, a job spec) get a named schema with `additionalProperties`/`serde_json::Value` fields where the content is the caller's, never a bare `object` as the whole answer.
- A response that cannot be typed because the service builds it from a `Value` is typed by changing the service to return the struct; do not stop at the edge.
- Do not edit `specs/data/v1/openapi.yaml` by hand; `loamz-data openapi` writes it.
- `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings` clean. Tests under two minutes (`timeout 120`).

## Order (the layering order; one commit per area, in this order)
audit (2), workspaces (22 + ide 4), iam (4), catalogs (10), lineage (1), lifecycle (3), storage: locations (12), volumes (9), tables (14), compute: api (25: runs, targets, statements), connections (10), secrets (5), knowledge (6), functions (3), features (8), serving (11), pipelines api (9) + overview (32) + quality (1), work/alerts (10), ai: gateway (5 + endpoints 9), mcp (3), mlflow api (7), kernel/system (health, ready), metrics (1). Counts are routes per file; a file may hold calls already in another area's section of the document, so check the committed path list for strays (`grep -c operationId` is the measure).

## Done when
`tests/it/openapi.rs` has `NOT_MOVED_YET = 0`; every operation has an id, a tag and a typed success answer or is marked `x-internal`; the full `it` suite is green on SQLite and PostgreSQL; `loamz-data openapi | diff - specs/data/v1/openapi.yaml` is empty.
Write `notes/cx-data-openapi.md` (what moved, what is internal and why, anything the wire format forced).
