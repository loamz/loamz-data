# HANDOFF: cx-knowledge

- **Changed:** Added the knowledge-base securable kind, `0203_knowledge.sql`, server-side indexing worker, hybrid/tree/graph/auto search, outline and section routes, and OpenAPI entries.
- **Decisions and why:** The sandbox emits JSONL only; the server embeds and persists vectors in its own tables. Tests use deterministic fake embeddings. Candidate source IDs are filtered by current grants before bounded search/outline reads. Search calls a no-op `TraceSink` until the lead adds its service-identity writer.
- **Known limitations:** The gateway embedder returns `no embedding endpoint is set up`; the gateway route is not available in this branch. Searches return a correlation `trace_id`, but no MLflow trace is persisted here. The lead will use `<catalog>.<schema>.<kb>__searches` for the trace experiment.
- **Not tested:** PostgreSQL (no `LOAMZ_TEST_POSTGRES_URL`), real sandbox execution of `index_job.py`, gateway embeddings, and persisted MLflow traces.
- **Risks introduced:** Indexing depends on completed runner output files and a server worker lease; malformed or oversized output fails the index run without replacing the prior index.
- **Checks run and why:** `scripts/heavy.sh cargo test -p loamz-data-server knowledge` (unit tests plus SQLite integration); `scripts/heavy.sh cargo test --workspace --test it -- the_routes_and_the_spec_agree`; `scripts/heavy.sh cargo fmt --all -- --check`; `git diff --check`. PostgreSQL tests were unavailable.
- **Report:** No full-check report was generated; this feature followed the focused-test build lane.

// WIRE: search tracing is stubbed behind TraceSink; the lead wires a service-identity writer.
