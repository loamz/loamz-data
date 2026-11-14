# MLflow artifact implementation notes

## Redirect spike

Run `scripts/heavy.sh env MLFLOW_DISABLE_AGENT_HINT=1 ~/.cache/loamz/mlflow-venv/bin/python bench/mlflow_artifact_redirect.py` with loopback networking. MLflow 3.18's `HttpArtifactRepository` follows a cross-origin 307 for PUT, preserves the file body, and drops the Loamz Authorization header; it follows GET and drops Authorization there too.

## Approved transfer decision

The lead approved bounded streaming for uploads with durable per-run reservations and recovery. Downloads stream too unless storage can guarantee all three required response headers. A temporary upload must not replace the visible object until complete; quotas and recovery need to work across processes and crashes.


## Revised location

Artifacts belong under the experiment catalog's `mlflow/<experiment>/<run>/` prefix, not in a volume. Only the gateway accesses this prefix. Table and volume credentials must be tested to cover only their distinct object folders.

## Recovery work still needed

The existing upload abstraction aborts a bucket multipart upload when dropped and removes a local temporary file on ordinary cancellation. A process crash can skip those destructors. Recovery must cover those provider multipart uploads and hidden local upload files as well as the database reservation and the completed staging key; a reservation sweep alone is insufficient. Do not expose the artifact routes until this and quota accounting are implemented and tested across crashes.

## Work left for the lead

1. Wire the artifact list, GET, PUT and DELETE routes into the gateway, API router and OpenAPI; keep multipart, presigned and other roots denied. Parse raw URL encoding safely, resolve both IDs through the workspace map and check they belong together; use experiment SELECT for reads and MODIFY for writes, with hidden objects returning 404.
2. Resolve the experiment's schema and catalog, and use `app.places` with the catalog folder and its location for `mlflow/<experiment id>/<run id>/<path>`; never create a volume. Rewrite upstream run artifact URIs to the gateway for the stock client, without trusting upstream or client-selected artifact roots.
3. Implement bounded streaming uploads with required and verified Content-Length, 256 MiB per file, 1 GiB and 2,000 files per run, per-run concurrency cap, a timeout and 413 for oversized bodies. Enforce limits atomically across server instances with durable database reservations before reading bytes.
4. Complete temp-key publication, replace semantics, audit and database accounting as a recoverable state machine. On success commit accounting with the `mlflow.artifact.write` audit; on failure release the reservation without damaging the old file. Handle concurrent overwrites and deletion, and recover safely at each crash point.
5. Sweep expired reservations, completed staging keys, abandoned local hidden temporary files and provider multipart uploads after a crash; test restart and retries. The storage publish primitive is not yet wired to an upload and its bucket behavior is not tested against a live provider.
6. Stream downloads unless signed responses can guarantee `application/octet-stream`, `attachment` and `nosniff`; enforce a 1,000-entry listing cap. Never interpret artifact bytes. Implement DELETE with MODIFY and audited durable quota accounting.
7. Add the requested fake-upstream route, hostile path, cross-experiment, cross-workspace and permission tests on SQLite and Postgres. Prove via actual routes and vended credentials that table/volume access cannot cover the artifact prefix; the current policy unit test alone does not prove this.
8. Extend the real MLflow client smoke for `log_artifact`, `log_text`, `log_dict`, list, download and a refused path. Run `scripts/heavy.sh make check`, the Postgres command in AGENTS.md, and the real smoke; capture their output. The full suites and smoke have not been run.
