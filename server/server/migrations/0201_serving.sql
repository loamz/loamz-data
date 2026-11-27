-- Serving endpoint definitions and the current run of each endpoint.
CREATE TABLE endpoint_defs (
    securable_id TEXT PRIMARY KEY REFERENCES securables(id) ON DELETE CASCADE,
    body TEXT NOT NULL,
    updated_ms BIGINT NOT NULL
);
