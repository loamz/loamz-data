-- Serving endpoint definitions and the current run of each endpoint.
CREATE TABLE endpoint_defs (
    securable_id TEXT PRIMARY KEY REFERENCES securables(id) ON DELETE CASCADE,
    body TEXT NOT NULL,
    updated_ms BIGINT NOT NULL,
    run_id TEXT NOT NULL DEFAULT '',
    activity_ms BIGINT NOT NULL DEFAULT 0,
    idle_ms BIGINT NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX endpoint_defs_run ON endpoint_defs (run_id) WHERE run_id <> '';

-- Payloads live here only while a call is in flight. Expired rows are swept by compute.
CREATE TABLE serve_requests (
    id TEXT PRIMARY KEY,
    endpoint_id TEXT NOT NULL REFERENCES endpoint_defs(securable_id) ON DELETE CASCADE,
    run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK (state IN ('queued', 'claimed', 'answered')),
    request_body TEXT NOT NULL,
    response_body TEXT NOT NULL DEFAULT '',
    response_status BIGINT NOT NULL DEFAULT 0,
    created_ms BIGINT NOT NULL,
    deadline_ms BIGINT NOT NULL
);
CREATE INDEX serve_requests_run ON serve_requests (run_id, state, created_ms, id);
CREATE INDEX serve_requests_endpoint ON serve_requests (endpoint_id, deadline_ms);
CREATE INDEX serve_requests_expiry ON serve_requests (deadline_ms);

-- Usage history keeps only metadata. Relay payloads are not copied here.
CREATE TABLE serving_calls (
    id TEXT PRIMARY KEY,
    endpoint_id TEXT NOT NULL REFERENCES endpoint_defs(securable_id) ON DELETE CASCADE,
    person TEXT NOT NULL,
    at_ms BIGINT NOT NULL,
    deadline_ms BIGINT NOT NULL,
    latency_ms BIGINT NOT NULL DEFAULT 0,
    status BIGINT NOT NULL DEFAULT 0,
    request_bytes BIGINT NOT NULL,
    response_bytes BIGINT NOT NULL DEFAULT 0
);
CREATE INDEX serving_calls_endpoint ON serving_calls (endpoint_id, at_ms);
CREATE INDEX serving_calls_pending ON serving_calls (deadline_ms) WHERE status = 0;
CREATE INDEX serving_calls_person ON serving_calls (person);
