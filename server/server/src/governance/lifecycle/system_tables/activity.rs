//! Workspace-scoped inputs for usage, lineage and audit tables.

use sqlx::{Any, Executor, any::AnyRow};

use super::model::Type::{self, Long, Text};
use crate::kernel::error::Result;

pub const GATEWAY: &[(&str, Type)] = &[
    ("endpoint", Text),
    ("person", Text),
    ("at", Long),
    ("input_tokens", Long),
    ("output_tokens", Long),
    ("cost_microusd", Long),
    ("status", Text),
];

pub const SERVING: &[(&str, Type)] = &[
    ("endpoint", Text),
    ("person", Text),
    ("at", Long),
    ("latency_ms", Long),
    ("status", Long),
    ("bytes", Long),
];

pub const LINEAGE: &[(&str, Type)] = &[
    ("source", Text),
    ("target", Text),
    ("source_kind", Text),
    ("target_kind", Text),
    ("at", Long),
];

pub const AUDIT: &[(&str, Type)] = &[
    ("at", Long),
    ("actor", Text),
    ("action", Text),
    ("target", Text),
    ("outcome", Text),
];

pub const GATEWAY_ROWS: &str =
    "SELECT g.trace_id AS source_id, g.endpoint, g.person, g.at_ms AS at, g.input_tokens,
       g.output_tokens, g.cost_microusd, g.status
     FROM gateway_calls g WHERE g.workspace_id = $1
       AND NOT EXISTS (SELECT 1 FROM system_exported_rows x WHERE x.table_id = $2 AND x.source_id = g.trace_id)
     ORDER BY g.at_ms, g.trace_id LIMIT 500";

pub const SERVING_ROWS: &str =
    "SELECT c.id AS source_id, e.name AS endpoint, c.person, c.at_ms AS at,
       c.latency_ms, c.status, c.request_bytes + c.response_bytes AS bytes
     FROM serving_calls c JOIN securables e ON e.id = c.endpoint_id
     WHERE e.workspace_id = $1 AND c.status <> 0
       AND NOT EXISTS (SELECT 1 FROM system_exported_rows x WHERE x.table_id = $2 AND x.source_id = c.id)
     ORDER BY c.at_ms, c.id LIMIT 500";

pub const LINEAGE_ROWS: &str =
    "SELECT l.id AS source_id,
       COALESCE(sc.name || '.', '') || COALESCE(ss.name || '.', '') || src.name AS source,
       COALESCE(dc.name || '.', '') || COALESCE(ds.name || '.', '') || dst.name AS target,
       l.src_kind AS source_kind, l.dst_kind AS target_kind, l.at_ms AS at
     FROM lineage_edges l JOIN securables src ON src.id = l.src_id AND src.workspace_id = l.workspace_id
       JOIN securables dst ON dst.id = l.dst_id AND dst.workspace_id = l.workspace_id
       LEFT JOIN securables ss ON ss.id = src.parent_id AND ss.workspace_id = l.workspace_id
       LEFT JOIN securables ds ON ds.id = dst.parent_id AND ds.workspace_id = l.workspace_id
       LEFT JOIN securables sc ON sc.id = ss.parent_id AND sc.workspace_id = l.workspace_id
       LEFT JOIN securables dc ON dc.id = ds.parent_id AND dc.workspace_id = l.workspace_id
     WHERE l.workspace_id = $1 AND src.state = 'active' AND dst.state = 'active'
       AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.id = l.run_id AND r.workspace_id = l.workspace_id
         AND (r.requested_by LIKE 'erased:%' OR r.on_behalf_of LIKE 'erased:%'))
       AND NOT EXISTS (SELECT 1 FROM system_exported_rows x WHERE x.table_id = $2 AND x.source_id = l.id)
     ORDER BY l.at_ms, l.id LIMIT 500";

// Only exact known action/target pairs qualify. Never infer workspace scope from an actor or
// from a substring of an unstructured target. Unresolved identities are omitted after erasure.
pub const AUDIT_ROWS: &str =
    "SELECT CAST(a.seq AS TEXT) AS source_id, a.at_ms AS at,
       CASE WHEN a.actor = 'system' THEN 'system' ELSE actor.name END AS actor,
       a.action, a.target, a.outcome
     FROM workspaces w JOIN audit a ON a.org_id = w.org_id
       LEFT JOIN audit_names actor ON actor.org_id = a.org_id AND actor.ref = a.actor
       LEFT JOIN audit_names delegated ON delegated.org_id = a.org_id AND delegated.ref = a.on_behalf_of
     WHERE w.id = $1 AND (a.actor = 'system' OR actor.name IS NOT NULL)
       AND (a.on_behalf_of = '' OR delegated.name IS NOT NULL)
       AND (
         (a.action IN ('workspace.create','workspace.rename') AND a.target = 'workspace ' || w.id)
         OR (a.action IN ('sql.submit','job.submit','run.cancel','run.finished') AND EXISTS (
           SELECT 1 FROM runs r WHERE r.org_id = w.org_id AND r.workspace_id = w.id
           AND a.target = 'run ' || r.id AND r.requested_by NOT LIKE 'erased:%'
           AND r.on_behalf_of NOT LIKE 'erased:%'))
         OR (a.action IN ('create.table','table.load','table.commit','table.policy.set') AND EXISTS (
           SELECT 1 FROM securables t WHERE t.org_id = w.org_id AND t.workspace_id = w.id
           AND t.kind = 'table' AND t.owner NOT LIKE 'system:%' AND a.target = 'table ' || t.id))
       )
       AND NOT EXISTS (SELECT 1 FROM system_exported_rows x WHERE x.table_id = $2 AND x.source_id = CAST(a.seq AS TEXT))
     ORDER BY a.seq LIMIT 500";

pub async fn rows<'e>(
    executor: impl Executor<'e, Database = Any>,
    query: &'static str,
    ws: &str,
    table: &str,
) -> Result<Vec<AnyRow>> {
    Ok(sqlx::query(query)
        .bind(ws)
        .bind(table)
        .fetch_all(executor)
        .await?)
}
