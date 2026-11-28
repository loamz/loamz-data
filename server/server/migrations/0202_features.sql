-- Feature views (proposal 0017): the checked definition of each, and the jobs that materialized or read them.
CREATE TABLE feature_defs (
    securable_id TEXT PRIMARY KEY REFERENCES securables(id) ON DELETE CASCADE,
    body         TEXT NOT NULL,
    updated_ms   BIGINT NOT NULL
);

-- One row per view a feature job touches (a materialization names one; a point-in-time join may name several): the history shown on the view.
CREATE TABLE feature_runs (
    run_id       TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    view_id      TEXT NOT NULL REFERENCES feature_defs(securable_id) ON DELETE CASCADE,
    op           TEXT NOT NULL,
    requested_by TEXT NOT NULL,
    created_ms   BIGINT NOT NULL,
    PRIMARY KEY (run_id, view_id)
);
CREATE INDEX feature_runs_view ON feature_runs (view_id, created_ms);
