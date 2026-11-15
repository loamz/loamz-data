-- Alerts on queries with webhook and email notifications (proposal 0019).
CREATE TABLE alerts (
    id              TEXT PRIMARY KEY,
    org_id          TEXT NOT NULL,
    workspace_id    TEXT NOT NULL,
    name            TEXT NOT NULL,
    owner           TEXT NOT NULL,
    sql             TEXT NOT NULL,
    condition       TEXT NOT NULL,
    cadence_kind    TEXT NOT NULL,
    cadence         TEXT NOT NULL,
    notify          TEXT NOT NULL,
    state           TEXT NOT NULL,
    last_checked_ms BIGINT NOT NULL DEFAULT 0,
    last_state      TEXT NOT NULL DEFAULT '',
    last_value      TEXT NOT NULL DEFAULT '',
    shared          BIGINT NOT NULL DEFAULT 0,
    next_run_ms     BIGINT NOT NULL,
    last_error      TEXT NOT NULL DEFAULT '',
    created_ms      BIGINT NOT NULL,
    updated_ms      BIGINT NOT NULL
);
CREATE INDEX alerts_workspace ON alerts (workspace_id, updated_ms);
CREATE INDEX alerts_due ON alerts (state, next_run_ms);

CREATE TABLE alert_history (
    id              TEXT PRIMARY KEY,
    alert_id        TEXT NOT NULL,
    workspace_id    TEXT NOT NULL,
    checked_ms      BIGINT NOT NULL,
    value           TEXT NOT NULL,
    verdict         TEXT NOT NULL,
    notified        BIGINT NOT NULL DEFAULT 0,
    error           TEXT NOT NULL DEFAULT ''
);
CREATE INDEX alert_history_alert ON alert_history (alert_id, checked_ms DESC);
CREATE INDEX alert_history_workspace ON alert_history (workspace_id, checked_ms DESC);
