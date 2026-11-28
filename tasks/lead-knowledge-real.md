# Knowledge, made real: embeddings through the gateway, and the page (branch task/lead-knowledge-real)

Read `tasks/README.md`, `AGENTS.md` (no stand-ins), `docs/proposals/0018-knowledge-bases.md` and `docs/product/stability-plan.md` (lane C, item 4).
Server (`compute/knowledge/`, spec, tests) and console (`web/src/screens/knowledge/`, `web/src/api.ts` knowledge section). Test rule: 2 minutes.

## Why
Hybrid search does not work. `compute/knowledge/embedder.rs` has `FakeEmbedder` (a hash of words: a stand-in a person can pick, `embedding: "fake"`)
and `GatewayEmbedder`, which always answers "no embedding endpoint is set up". The definition's `embedding` is `fake | gateway`, so there is no way to
say which model. The page was written against a guessed shape: it sends `{kind:"hybrid", embedding, chunk}` and `{kind:"graph", extractor}`, which the
server refuses (`deny_unknown_fields`), so creating a knowledge base from the page fails. The page also shows "Unknown" state because it did not
read the new `GET /api/v1/workspaces/{ws}/knowledge/{id}` (on main: description, strategies, state, documents, chunks, indexed_ms, last_run, and the
definition only for those who may modify).

## Do
1. **Real embeddings:** `definition.embedding` names a gateway endpoint of kind `embedding` (the gateway lists them: `ai/gateway/endpoints.rs`;
   validate at create that it exists and the creator may use it). Remove `FakeEmbedder` and the `"fake"` choice from product code. Embed through the
   gateway door **as the person** (indexing: the person who asked; search: the caller), the OpenAI `/v1/embeddings` shape the door already serves,
   so budgets, usage and traces apply. The vector size comes from the endpoint's answer: store it per knowledge base (replace the fixed
   `VECTOR_SIZE`), refuse an answer of another size than the index has, and say "re-index" in the error when the endpoint's model changed. Batch
   inputs, limit tokens per call, retry a 429 with backoff, and treat a gateway refusal as the task's honest error (visible in `last_run.error`).
2. **Tests without a stand-in in the product:** the provider is external, so the tests start a tiny OpenAI-compatible embeddings server (in the test
   only) and register it as a real endpoint through the real gateway routes and a real MLflow (see how `tests/it/mlflow.rs` and the gateway tests
   start theirs; if the harness cannot, say so and prove it with `scripts/knowledge-smoke.py` against your own server instead). Update the existing
   knowledge tests, which use `"fake"`.
3. **Graph strategy:** the definition's graph has no model at all today. Give it `extractor: <chat endpoint>` (server shape and validation, as in 1) if
   the index job really uses one; if the graph strategy is not implemented end to end, say so in the handoff and remove the choice from the page
   rather than offering it.
4. **The page:** create sends the server's real shape (top-level `embedding`, hybrid with `chunk`, graph per 3); the list and detail read
   `GET /knowledge/{id}`: state dot (not indexed, indexing, ready, failed with the error), documents, chunks, last indexed, the Index button
   (needs MODIFY; disable while indexing, refresh every 5 s), sources shown only when the server sends the definition. No `Unknown`, no empty
   definitions. `pnpm exec tsc --noEmit` and `pnpm test` pass; check it live as ana and bob on a Vite server for your worktree on another port
   against the API on 127.0.0.1:8020 (not the site on 5180); do not stop the dev stack.
5. Docs: the knowledge page in `docs-site`, the spec and `gen_api.py` regenerated.

## Done means
Focused tests on SQLite and Postgres and the layering test pass, clippy is clean, and your handoff `notes/lead-knowledge-real-handoff.md` says what you ran
and could not. Commit on your branch with short subjects, no trailers; do not push or merge.
