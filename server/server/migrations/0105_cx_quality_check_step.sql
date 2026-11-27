-- Data quality (proposal 0019): results of pipeline check steps.
CREATE TABLE quality_results (
    id          TEXT PRIMARY KEY,
    pipeline_id TEXT NOT NULL,
    step        TEXT NOT NULL,
    run_key     TEXT NOT NULL,
    passed      BIGINT NOT NULL,
    value       TEXT NOT NULL,
    at_ms       BIGINT NOT NULL,
    FOREIGN KEY (pipeline_id) REFERENCES securables(id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX quality_results_run ON quality_results (pipeline_id, run_key);
CREATE INDEX quality_results_step ON quality_results (pipeline_id, step, at_ms DESC);
CREATE INDEX quality_results_at ON quality_results (at_ms DESC);

CREATE TABLE quality_pending (
    run_id      TEXT PRIMARY KEY,
    pipeline_id TEXT NOT NULL,
    step        TEXT NOT NULL,
    run_key     TEXT NOT NULL,
    FOREIGN KEY (pipeline_id) REFERENCES securables(id) ON DELETE CASCADE
);
