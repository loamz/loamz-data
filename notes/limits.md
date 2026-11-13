# Abuse limits

## Phase 1: think

### Goal and done

Add beta abuse controls in the server, not a proxy: rate-limit authenticated
identities in the shared HTTP edge, bound request bodies by route class, let a
platform admin suspend/resume an organization, and let account admins set
account-wide caps for active runs, workspaces, storage locations, and service
principals. A refusal must be explicit, use problem+json, and not leave a
partial write. Organization suspension must persist, be audited atomically,
stop queued work and signal running work to cancel. New routes appear in
OpenAPI. Focused tests run on SQLite and Postgres; final `scripts/heavy.sh make
check` and the documented Postgres suite run once each, serially.

### Decisions and contracts

1. **Rate limit identity:** key by `(identity kind, subject)`, so `user:x` and
   `sp:x` never share a bucket. Use a token bucket with configurable rate and
   burst; a 429 problem response carries `Retry-After` seconds and increments
   a low-cardinality rejection counter. Reject a retry without consuming more
   than one token attempt; do not identify callers by raw bearer token.
2. **Body class:** small JSON routes use a configurable small ceiling; volume
   file PUT routes use the existing upload ceiling (also configurable). Enforce
   actual streamed bytes, not just `Content-Length`, and return the normal
   problem document on overflow.
3. **Suspension:** persist suspension state on the organization row. Add
   `PUT /api/v1/platform/orgs/{org}/suspension` with
   `{"suspended": true|false}` for platform admins only. Keep route context lookup before exposing state;
   reject suspended org requests with a clear 503 except the platform-admin
   resume operation. The state flip, run cancellation request, and audit entry
   share one transaction. Already-running side effects cannot be rolled back;
   admission/lease checks must close that race as far as the existing run
   lifecycle permits.
4. **Caps:** use sparse positive rows in `org_quotas`, keyed by account and
   cap name; absence means use the existing global run cap or no additional
   cap. Account admins can read/set/clear the cap set through
   `/api/v1/orgs/{org}/entitlements`. Serialize each count-and-create against
   the organization row in the same transaction. Reject reaching a cap before
   inserting and audit the cap change.

### Attack and failure inventory

| Risk | Where it can appear / required check |
|---|---|
| A person and service principal share the same subject string | `kernel/auth.rs` identity kind and the rate-limit key. |
| All valid tokens for one subject evade limits via token rotation | The rate-limit key must not use the raw token. |
| Retry after 429 yields an immediate success due to token refill rounding | Token-bucket arithmetic and `Retry-After`; deterministic unit test. |
| An attacker creates many keys and exhausts limiter memory | Bounded/expired bucket cleanup in kernel state. |
| Unauthenticated traffic is incorrectly charged to one shared identity | Identity extraction; decide whether it is exempt or separately bounded. |
| `Content-Length` is absent or forged | Body limit must inspect actual stream frames. |
| Chunked volume upload bypasses JSON body limit | Route-class body middleware and an integration request. |
| JSON body ceiling accidentally blocks valid volume uploads | Route classification in the router. |
| Some JSON mutation route misses the ceiling | Router-wide default and route test; special-case only file uploads. |
| Body-limit error is plain text rather than problem+json | Kernel error conversion. |
| A valid but suspended token continues through workspace routes | `WsCtx::build` and all context-backed handlers. |
| Direct org route bypasses suspension check | `OrgCtx::from_request_parts`. |
| Service-principal token bypasses organization suspension | Identity kind and workspace/org context checks. |
| Platform admin cannot resume a suspended organization | Suspension route must check platform role before organization-state rejection. |
| User can suspend another organization without platform role | Suspension API authorization and denial test. |
| Suspend occurs while a request is already admitted | Organization-row lock/check in mutating transaction and request/lease checks. |
| Queued run starts after suspension | `compute::service::authorize_lease` and lease tests. |
| Running work is not asked to stop | `runs.cancel` update in suspend transaction and heartbeat behavior. |
| Suspension cancels completed work or loses run results | Update only queued/running runs with existing state semantics. |
| Suspend state changes without its audit row | One Uow transaction and audit-chain assertion. |
| Concurrent create requests exceed workspace/location/SP cap | Lock organization row during count and insert; run SQLite/Postgres integration. |
| Cap set to zero/negative or overflow value | Input validation at org entitlement boundary. |
| Lowering a cap below current use deletes existing data | Cap update may set a lower ceiling; no destructive retroactive action, future creations fail. |
| Cap count omits resources in a second workspace | Counts include every workspace in the organization. |
| Service principal counts cross organizations | Scope count through workspace.org_id. |
| Organization workspace creation races suspension | Context state check and same-org transaction locking. |
| Rate rejection leaks identity in metrics labels | Only aggregate rejection counter; no subject labels. |

### What needs runtime evidence

- Axum's body extraction and current volume PUT route behavior under a
  streaming body limit.
- Whether a failed/aborted body stream is mapped to the common problem format.
- SQLite and Postgres lock behavior for simultaneous suspend/admission and
  simultaneous cap/count/create operations.
- Whether queued and running run transitions accept cancellation atomically
  with the organization state change.
- Existing route/OpenAPI consistency test behavior with the new endpoints.

## Phase 2: test-first evidence

The focused `scripts/heavy.sh cargo test -p loamz-data-server --test limits --
--nocapture` target compiled after fixing a test-lifetime mistake. Before the
implementation, its SQLite cases failed at the expected missing behavior:

- `request_rate_limit_returns_retry_after`: 40 authenticated requests were
  accepted instead of returning 429.
- `json_bodies_are_limited_separately_from_volume_uploads`: an oversized JSON
  body reached validation and returned 400 instead of 413.
- `platform_admin_can_suspend_cancel_work_and_resume_an_org`: the suspension
  route returned 404.
- `account_admin_caps_apply_across_all_workspaces`: the org entitlement route
  returned 404.

Postgres cases were ignored in this focused run because
`LOAMZ_TEST_POSTGRES_URL` was not set.

## Phase 3: build

- Added the bounded token bucket at identity extraction, a rejection metric,
  `Retry-After`, and body buffering with an actual byte ceiling. Volume PUTs
  retain their streaming upload ceiling.
- Added persistent suspension and sparse account caps to `0001_init.sql`.
  Platform-admin suspension/resume changes, queued cancellation, running
  cancellation flags, and their audit entry are transactional.
- Added active-org checks to organization/workspace contexts and audited
  mutations, and serialized account-wide counts with resource creation.
- Added the entitlement and platform suspension routes to OpenAPI.
- Focused validation:
  `scripts/heavy.sh cargo test -p loamz-data-server --test limits -- --nocapture`
  passed all 6 SQLite cases. Its 6 Postgres cases were skipped because the
  test URL was not set.

## Phase 4: hostile review

| Problem found | Change and regression test |
|---|---|
| A test only proved queued work was cancelled, not running work. | Assert running work receives `cancel = 1` in `platform_admin_can_suspend_cancel_work_and_resume_an_org`. |
| Suspension could change state without proving the two audit actions were recorded. | Assert both actions in `platform_admin_can_suspend_cancel_work_and_resume_an_org`. |
| Simultaneous creates could exceed a cap despite sequential checks passing. | Count and create under the organization lock; `concurrent_resource_creation_respects_account_cap` requires one success and one 409. |

Additional edge tests cover hidden non-platform suspension access,
invalid entitlement values, rejection metrics, and a volume upload larger than
the JSON ceiling.

The first full-check attempt stopped at an existing `clippy::doc_markdown`
warning in `server/runner/src/broker.rs` (`DuckDB` lacked backticks), before
checking this change. I made that one-word documentation fix because the
required repository check otherwise cannot pass; no runtime behavior changed.
The next lint pass found style warnings in the new error and test code; I
merged equivalent error arms, used explicit duration constructors, and split
the long cap test before rerunning the full check.

Final validation was serial and successful:

- `scripts/heavy.sh make check` — Rust format/clippy/tests and web checks passed;
  final web output: `Test Files 2 passed (2)`, `Tests 25 passed (25)`.
- `scripts/heavy.sh env LOAMZ_TEST_POSTGRES_URL=postgres://data:data-dev-only@127.0.0.1:55434/data cargo test -p loamz-data-server -- --include-ignored --skip openbao_live`
  — final database cases include `tests/limits.rs`: `12 passed; 0 failed`;
  final output: `Doc-tests loamz_data_server` with `0 passed; 0 failed`.
