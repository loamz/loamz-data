-- Lineage edges between securables (proposal 0020).
-- Records where tables come from and go to, with deduplication per (src, dst, via).
CREATE TABLE lineage_edges (
    id            TEXT PRIMARY KEY,
    workspace_id  TEXT NOT NULL,
    src_kind      TEXT NOT NULL,
    src_id        TEXT NOT NULL,
    dst_kind      TEXT NOT NULL,
    dst_id        TEXT NOT NULL,
    via_kind      TEXT NOT NULL,
    via_id        TEXT NOT NULL,
    via_name      TEXT NOT NULL DEFAULT '',
    run_id        TEXT NOT NULL,
    at_ms         BIGINT NOT NULL,
    count         BIGINT NOT NULL DEFAULT 1,
    UNIQUE (workspace_id, src_id, dst_id, via_kind, via_id)
);
CREATE INDEX lineage_edges_src ON lineage_edges (workspace_id, src_id);
CREATE INDEX lineage_edges_dst ON lineage_edges (workspace_id, dst_id);
CREATE INDEX lineage_edges_via ON lineage_edges (via_id);
