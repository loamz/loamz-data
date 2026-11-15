-- The AI gateway (proposal 0015): who may use which endpoint, and what an endpoint says about itself that MLflow does not keep.
-- Endpoints, model definitions and provider keys live in MLflow (its own roles and workspaces, proposal 0013); the keys are encrypted there with a
-- passphrase from OpenBao. Access is written here first and synced to MLflow roles as `USE` on the endpoint's generated id.
CREATE TABLE gateway_access (
    workspace_id TEXT NOT NULL,
    endpoint_id  TEXT NOT NULL,
    principal    TEXT NOT NULL,
    granted_by   TEXT NOT NULL,
    created_ms   BIGINT NOT NULL,
    PRIMARY KEY (workspace_id, endpoint_id, principal)
);
CREATE INDEX gateway_access_principal ON gateway_access (workspace_id, principal);

CREATE TABLE gateway_endpoint_meta (
    workspace_id TEXT NOT NULL,
    endpoint_id  TEXT NOT NULL,
    description  TEXT NOT NULL,
    kind         TEXT NOT NULL,
    created_by   TEXT NOT NULL,
    PRIMARY KEY (workspace_id, endpoint_id)
);
