-- Jupyter kernels running on compute targets for workspaces.
CREATE TABLE kernels (
    id               TEXT PRIMARY KEY,
    org_id           TEXT NOT NULL,
    workspace_id     TEXT NOT NULL,
    target_id        TEXT NOT NULL,
    run_id           TEXT NOT NULL,
    name             TEXT NOT NULL,
    environment      TEXT NOT NULL,
    state            TEXT NOT NULL,
    created_by       TEXT NOT NULL,
    created_ms       BIGINT NOT NULL,
    last_activity_ms BIGINT NOT NULL,
    terminated_ms    BIGINT NOT NULL DEFAULT 0
);

CREATE INDEX idx_kernels_workspace ON kernels (workspace_id, state);
