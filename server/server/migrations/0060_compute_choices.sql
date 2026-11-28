-- The compute a person chose for their BI queries in a workspace (SQL Lab's compute picker). None: the workspace picks.
CREATE TABLE compute_choices (
    workspace_id TEXT NOT NULL,
    person       TEXT NOT NULL,
    target_id    TEXT NOT NULL,
    updated_ms   BIGINT NOT NULL,
    PRIMARY KEY (workspace_id, person)
);
