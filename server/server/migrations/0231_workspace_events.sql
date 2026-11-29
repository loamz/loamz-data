-- What happened in a workspace, for those who may react to it (an automation wakes on these). Written in the same transaction as the change.
CREATE TABLE workspace_events (
    id TEXT NOT NULL PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    org_id TEXT NOT NULL,
    created_ms BIGINT NOT NULL,
    kind TEXT NOT NULL,
    subject_type TEXT NOT NULL,
    subject_id TEXT NOT NULL,
    subject_name TEXT NOT NULL,
    actor TEXT NOT NULL,
    detail TEXT NOT NULL
);
CREATE INDEX workspace_events_feed ON workspace_events (workspace_id, created_ms, id);
