-- Workspace-owned activity catalogs and checkpoints.
CREATE TABLE system_exports (
    workspace_id TEXT PRIMARY KEY,
    next_ms BIGINT NOT NULL DEFAULT 0
);

CREATE TABLE system_exported_rows (
    table_id TEXT NOT NULL REFERENCES securables(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL,
    PRIMARY KEY (table_id, source_id)
);

-- Reserve the catalog for existing workspaces where the name is still free.
INSERT INTO securables (id, org_id, workspace_id, folder, kind, parent_id, name, owner,
                        classification, placement, consistency, state, created_ms, metadata)
SELECT 'system-' || id, org_id, id, id || '/system-' || id, 'catalog', '', 'system', 'system:' || id,
       'normal', 'local', 'transaction', 'active', created_ms, ''
FROM workspaces
WHERE NOT EXISTS (
    SELECT 1 FROM securables s WHERE s.workspace_id = workspaces.id AND s.parent_id = '' AND s.name = 'system'
);
INSERT INTO system_exports (workspace_id)
SELECT id FROM workspaces WHERE EXISTS (SELECT 1 FROM securables s WHERE s.id = 'system-' || workspaces.id);
