-- External database connections (connections/<ws>/<name>#password in OpenBao).
CREATE TABLE connections (
    workspace_id    TEXT NOT NULL,
    org_id          TEXT NOT NULL,
    name            TEXT NOT NULL,
    kind            TEXT NOT NULL,
    host            TEXT NOT NULL,
    port            BIGINT,
    database        TEXT NOT NULL DEFAULT '',
    username        TEXT NOT NULL DEFAULT '',
    secret_path     TEXT NOT NULL,
    secret_version  BIGINT NOT NULL DEFAULT 1,
    allowed_hosts   TEXT NOT NULL DEFAULT '[]',
    last_tested_ms  BIGINT,
    status          TEXT NOT NULL DEFAULT 'untested',
    created_by      TEXT NOT NULL,
    created_ms      BIGINT NOT NULL,
    updated_ms      BIGINT NOT NULL,
    PRIMARY KEY (workspace_id, name)
);
