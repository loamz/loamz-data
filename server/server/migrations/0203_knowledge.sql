CREATE TABLE kb_defs (
    securable_id TEXT PRIMARY KEY REFERENCES securables(id) ON DELETE CASCADE,
    body         TEXT NOT NULL,
    updated_ms   BIGINT NOT NULL
);

CREATE TABLE kb_index_runs (
    run_id           TEXT PRIMARY KEY REFERENCES runs(id) ON DELETE CASCADE,
    kb_id            TEXT NOT NULL REFERENCES kb_defs(securable_id) ON DELETE CASCADE,
    output_volume_id TEXT NOT NULL REFERENCES securables(id) ON DELETE CASCADE,
    requested_by     TEXT NOT NULL,
    embedding        TEXT NOT NULL,
    state            TEXT NOT NULL,
    worker_id        TEXT NOT NULL DEFAULT '',
    lease_until      BIGINT NOT NULL DEFAULT 0,
    attempts         BIGINT NOT NULL DEFAULT 0,
    error            TEXT NOT NULL DEFAULT '',
    created_ms       BIGINT NOT NULL,
    updated_ms       BIGINT NOT NULL
);
CREATE INDEX kb_index_runs_due ON kb_index_runs (state, lease_until, created_ms);
CREATE UNIQUE INDEX kb_index_one_worker ON kb_index_runs (kb_id) WHERE state = 'processing';

CREATE TABLE kb_state (
    kb_id       TEXT NOT NULL REFERENCES kb_defs(securable_id) ON DELETE CASCADE,
    source_id   TEXT NOT NULL REFERENCES securables(id) ON DELETE CASCADE,
    path        TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    indexed_ms  BIGINT NOT NULL,
    PRIMARY KEY (kb_id, source_id, path)
);

CREATE TABLE kb_chunks (
    kb_id       TEXT NOT NULL REFERENCES kb_defs(securable_id) ON DELETE CASCADE,
    chunk_id    TEXT NOT NULL,
    source_id   TEXT NOT NULL REFERENCES securables(id) ON DELETE CASCADE,
    source_kind TEXT NOT NULL,
    path        TEXT NOT NULL,
    section     TEXT NOT NULL,
    title       TEXT NOT NULL,
    text        TEXT NOT NULL,
    tokens      TEXT NOT NULL,
    embedding   BYTEA NOT NULL,
    content_hash TEXT NOT NULL,
    PRIMARY KEY (kb_id, chunk_id)
);
CREATE INDEX kb_chunks_source ON kb_chunks (kb_id, source_id);

CREATE TABLE kb_outline (
    kb_id       TEXT NOT NULL REFERENCES kb_defs(securable_id) ON DELETE CASCADE,
    source_id   TEXT NOT NULL REFERENCES securables(id) ON DELETE CASCADE,
    path        TEXT NOT NULL,
    node_id     TEXT NOT NULL,
    parent_id   TEXT NOT NULL,
    title       TEXT NOT NULL,
    level       BIGINT NOT NULL,
    text        TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    PRIMARY KEY (kb_id, source_id, path, node_id)
);
CREATE INDEX kb_outline_source ON kb_outline (kb_id, source_id, path);

CREATE TABLE kb_graph_nodes (
    kb_id       TEXT NOT NULL REFERENCES kb_defs(securable_id) ON DELETE CASCADE,
    source_id   TEXT NOT NULL REFERENCES securables(id) ON DELETE CASCADE,
    path        TEXT NOT NULL,
    chunk_id    TEXT NOT NULL,
    node_id     TEXT NOT NULL,
    kind        TEXT NOT NULL,
    name        TEXT NOT NULL,
    PRIMARY KEY (kb_id, chunk_id, node_id)
);
CREATE INDEX kb_graph_nodes_source ON kb_graph_nodes (kb_id, source_id);

CREATE TABLE kb_graph_edges (
    kb_id       TEXT NOT NULL REFERENCES kb_defs(securable_id) ON DELETE CASCADE,
    source_id   TEXT NOT NULL REFERENCES securables(id) ON DELETE CASCADE,
    path        TEXT NOT NULL,
    chunk_id    TEXT NOT NULL,
    src         TEXT NOT NULL,
    rel         TEXT NOT NULL,
    dst         TEXT NOT NULL,
    PRIMARY KEY (kb_id, chunk_id, src, rel, dst)
);
CREATE INDEX kb_graph_edges_source ON kb_graph_edges (kb_id, source_id);
