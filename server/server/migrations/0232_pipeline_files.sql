-- The claim and the queued import are committed together. A failed queue leaves no claim.
CREATE TABLE pipeline_ingest_files (
    pipeline_id TEXT NOT NULL,
    step        TEXT NOT NULL,
    path        TEXT NOT NULL,
    size        BIGINT NOT NULL,
    run_id      TEXT NOT NULL,
    PRIMARY KEY (pipeline_id, step, path, size),
    FOREIGN KEY (pipeline_id) REFERENCES pipeline_defs(securable_id) ON DELETE CASCADE
);
