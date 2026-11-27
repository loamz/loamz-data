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
