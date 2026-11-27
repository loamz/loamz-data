# Handoff for serving items 1 and 2

- Endpoints are catalog objects with checked definitions and the CREATE_ENDPOINT, SELECT, MODIFY and MANAGE privileges. The owner chooses the model and the workspace secret names. A modifier can tune a stopped endpoint and start or stop its run.
- Start uses the normal compute queue and run caps. The server checks the current owner's right to read the registered model and the model catalog's compute policy at lease and heartbeat. The agent sends `ready=true` to the existing run heartbeat only after the local model server accepts requests. A serve lease uses `timeout_s: 0` and carries no general purpose credential. Its spec carries the endpoint ID, model ID, owner and saved definition.
- Stop cancels queued work immediately. Running work stops on the agent's next heartbeat. The endpoint cannot start a replacement until that run ends. The reaper cancels idle ready runs when minimum instances is zero. A minimum of one keeps an explicitly started run alive when idle and does not start a run by itself.
- The owner can name secret references in the definition. Model fetch authorization for the runner and delivery of those secrets still need a scoped protocol. The existing runner was not changed and a real MLflow model was not started. Invocation relay, request activity tracking, stats and the logs route are outside these two items. The relay must update activity and coordinate idle cancellation with in-flight calls.
- The focused serving integration tests use an agent that exercises the actual lease, heartbeat and completion routes. They cover both databases. The layering test checks the new module. Full-check and smoke were outside the requested test scope.

## WIRE

- `compute/mod.rs` declares serving. `lib.rs` merges its routes. Migration `0201_serving.sql` creates the endpoint definitions and current run pointer.
- Catalog model, create dispatch, create privileges and path display support endpoints. `compute/service.rs` uses the shared queue for serve runs and handles serve leases and idle runs. `compute/api.rs` accepts the readiness flag on the existing heartbeat.
- OpenAPI lists the catalog definition, status, start, stop and readiness contracts. The integration test binary includes `serving`, and the layering test counts the new service.
