//! Lineage service: records edges between securables and answers lineage queries.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::{
    governance::{audit::service::Uow, catalogs::service as catalogs, iam::service as iam},
    kernel::{
        auth::Identity,
        authz::{Privilege, Side},
        error::{Error, Result},
        new_id, now_ms,
        state::App,
    },
};

use super::{
    model::{Direction, LineageEdge, LineageGraph, LineageNode, LineageVia},
    store,
};

/// Parameters passed to [`record`] on run completion.
pub struct RunRecordInfo<'a> {
    pub workspace_id: &'a str,
    pub org_id: &'a str,
    pub run_id: &'a str,
    pub run_kind: &'a str,
    pub run_title: &'a str,
    pub run_spec: &'a str,
    pub outcome_state: &'a str,
    pub pipeline_id: Option<&'a str>,
}

/// Records lineage edges resulting from a completed run.
///
/// # Errors
/// The database could not be written.
#[allow(clippy::too_many_lines)]
pub async fn record(uow: &mut Uow<'_>, _app: &App, info: RunRecordInfo<'_>) -> Result<()> {
    if info.outcome_state != "succeeded" {
        return Ok(());
    }

    let Ok(spec) = serde_json::from_str::<Value>(info.run_spec) else {
        return Ok(());
    };

    let (via_kind, via_id, via_name) = if let Some(pid) = info.pipeline_id {
        let name = store::securable_name(&mut *uow.tx, pid)
            .await?
            .unwrap_or_else(|| pid.to_string());
        ("pipeline", pid.to_string(), name)
    } else if let Some(pid) = spec
        .get("pipeline_id")
        .or_else(|| spec.get("pipeline"))
        .and_then(Value::as_str)
    {
        let name = store::securable_name(&mut *uow.tx, pid)
            .await?
            .unwrap_or_else(|| pid.to_string());
        ("pipeline", pid.to_string(), name)
    } else {
        ("run", info.run_id.to_string(), info.run_title.to_string())
    };

    let mut sources: Vec<(String, String)> = Vec::new();
    let mut destinations: Vec<(String, String)> = Vec::new();

    if info.run_kind == "sql" {
        if let Some(tables) = spec.get("tables").and_then(Value::as_array) {
            for table in tables {
                if let Some(id) = table.get("id").and_then(Value::as_str) {
                    sources.push(("table".to_string(), id.to_string()));
                }
            }
        }
        if let Some(target) = spec.get("target_table").filter(|t| !t.is_null())
            && let Some(id) = target.get("id").and_then(Value::as_str)
        {
            let kind = target
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("table")
                .to_string();
            destinations.push((kind, id.to_string()));
        }
    } else if info.run_kind == "job" {
        // Maintenance jobs (compact, expire) record no lineage edges.
        let action = spec.get("action").and_then(Value::as_str).unwrap_or("");
        if action == "compact"
            || action == "expire"
            || info.run_title.starts_with("Compact ")
            || info.run_title.starts_with("Expire snapshots for ")
        {
            return Ok(());
        }

        if let Some(inputs) = spec.get("inputs").and_then(Value::as_array) {
            for input in inputs {
                if let Some(id) = input.get("id").and_then(Value::as_str) {
                    let kind = input
                        .get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("table")
                        .to_string();
                    sources.push((kind, id.to_string()));
                }
            }
        }
        if let Some(reads) = spec.get("reads").and_then(Value::as_array) {
            for read in reads {
                if let Some(id) = read.get("id").and_then(Value::as_str) {
                    sources.push(("volume".to_string(), id.to_string()));
                }
            }
        }
        if let Some(conns) = spec.get("connections").and_then(Value::as_array) {
            for conn in conns {
                if let Some(name) = conn.as_str().filter(|s| !s.is_empty()) {
                    sources.push(("connection".to_string(), name.to_string()));
                }
            }
        }
        if let Some(writes) = spec.get("table_writes").and_then(Value::as_array) {
            for write in writes {
                if let Some(id) = write.get("id").and_then(Value::as_str) {
                    destinations.push(("table".to_string(), id.to_string()));
                } else if let Some(name) = write.get("name").and_then(Value::as_str) {
                    let parts: Vec<&str> = name.split('.').collect();
                    if parts.len() == 3
                        && let Ok(Some(id)) = store::resolve_table_id(
                            &mut uow.tx,
                            info.workspace_id,
                            parts[0],
                            parts[1],
                            parts[2],
                        )
                        .await
                    {
                        destinations.push(("table".to_string(), id));
                    }
                }
            }
        }
        // A feature job: materializing feeds its views; a point-in-time join reads them.
        if let Some(features) = spec.get("features") {
            let op = features.get("op").and_then(Value::as_str).unwrap_or("");
            for view in features
                .get("views")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let side = if op == "materialize" {
                    &mut destinations
                } else {
                    &mut sources
                };
                side.push(("feature_view".to_string(), view.to_string()));
            }
        }
        if let Some(output) = spec
            .get("output")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            destinations.push(("volume".to_string(), output.to_string()));
        }
        if let Some(commit_vol) = spec
            .get("commit")
            .and_then(|c| c.get("volume"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            destinations.push(("volume".to_string(), commit_vol.to_string()));
        }
    }

    sources.sort();
    sources.dedup();
    destinations.sort();
    destinations.dedup();

    let now = now_ms();
    for (src_kind, src_id) in &sources {
        for (dst_kind, dst_id) in &destinations {
            if src_id == dst_id {
                continue;
            }
            store::upsert(
                &mut *uow.tx,
                &new_id(),
                info.workspace_id,
                src_kind,
                src_id,
                dst_kind,
                dst_id,
                via_kind,
                &via_id,
                &via_name,
                info.run_id,
                now,
            )
            .await?;
        }
    }

    Ok(())
}

/// Records that a serving endpoint was started for a model that reads these feature views: an edge from each view to the endpoint, in the
/// same transaction as the start.
///
/// # Errors
/// The database could not be written.
pub async fn serving(
    conn: &mut sqlx::AnyConnection,
    workspace: &str,
    views: &[String],
    endpoint: &str,
    name: &str,
    run: &str,
) -> Result<()> {
    for view in views {
        store::upsert(
            &mut *conn,
            &new_id(),
            workspace,
            "feature_view",
            view,
            "endpoint",
            endpoint,
            "serving",
            endpoint,
            name,
            run,
            now_ms(),
        )
        .await?;
    }
    Ok(())
}

/// Removes all edges involving the dropped or erased securable.
///
/// # Errors
/// The database could not be written.
pub async fn forget_securable(uow: &mut Uow<'_>, securable: &str) -> Result<()> {
    store::delete_for_securable(&mut *uow.tx, securable).await
}

/// Answers a lineage query for a securable, dropping nodes the caller may not browse.
///
/// # Errors
/// `NotFound` if the root securable does not exist or caller may not browse it.
#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub async fn get(
    app: &App,
    identity: &Identity,
    workspace: &str,
    org: &str,
    sides: &[Side],
    id: &str,
    direction: Direction,
    depth: u32,
) -> Result<LineageGraph> {
    let (root_entry, root_target) = catalogs::target_in(app, workspace, org, id).await?;
    let grants = iam::grants_of(app, org, sides).await?;
    if !iam::visible(sides, &grants, &root_target)
        || !iam::within_scope(identity, Privilege::Browse, &root_target)
    {
        return Err(Error::NotFound("not found".into()));
    }

    let root_path = catalogs::display_path(app, org, &root_entry)
        .await
        .unwrap_or_else(|_| root_entry.name.clone());

    let mut nodes: HashMap<String, LineageNode> = HashMap::new();
    nodes.insert(
        root_entry.id.clone(),
        LineageNode {
            id: root_entry.id.clone(),
            kind: root_entry.kind.as_str().to_string(),
            name: root_entry.name.clone(),
            path: root_path,
        },
    );

    let mut edges: Vec<LineageEdge> = Vec::new();
    let mut edge_keys: HashSet<(String, String, String, String)> = HashSet::new();
    let mut current_level = vec![root_entry.id];
    let max_depth = depth.clamp(1, 5);
    let mut visible_cache: HashMap<String, Option<LineageNode>> = HashMap::new();

    for _ in 0..max_depth {
        if current_level.is_empty() || nodes.len() >= 200 {
            break;
        }
        let mut next_level = Vec::new();

        for curr_id in &current_level {
            if direction == Direction::Down || direction == Direction::Both {
                let down = store::edges_from_src(app.db.pool(), workspace, curr_id).await?;
                for e in down {
                    if nodes.len() >= 200 {
                        break;
                    }
                    let other_node = if let Some(cached) = visible_cache.get(&e.dst_id) {
                        cached.clone()
                    } else {
                        let looked_up =
                            match catalogs::target_in(app, workspace, org, &e.dst_id).await {
                                Ok((entry, target)) => {
                                    if iam::visible(sides, &grants, &target)
                                        && iam::within_scope(identity, Privilege::Browse, &target)
                                    {
                                        let path = catalogs::display_path(app, org, &entry)
                                            .await
                                            .unwrap_or_else(|_| entry.name.clone());
                                        Some(LineageNode {
                                            id: entry.id.clone(),
                                            kind: entry.kind.as_str().to_string(),
                                            name: entry.name.clone(),
                                            path,
                                        })
                                    } else {
                                        None
                                    }
                                }
                                Err(_) => None,
                            };
                        visible_cache.insert(e.dst_id.clone(), looked_up.clone());
                        looked_up
                    };

                    if let Some(node) = other_node {
                        let key = (
                            e.src_id.clone(),
                            e.dst_id.clone(),
                            e.via_kind.clone(),
                            e.via_id.clone(),
                        );
                        if !edge_keys.contains(&key) {
                            edge_keys.insert(key);
                            edges.push(LineageEdge {
                                src: e.src_id,
                                dst: e.dst_id.clone(),
                                via: LineageVia {
                                    kind: e.via_kind,
                                    id: e.via_id,
                                    name: e.via_name,
                                },
                                last_ms: e.at_ms,
                                count: e.count,
                            });
                        }
                        if !nodes.contains_key(&e.dst_id) {
                            nodes.insert(e.dst_id.clone(), node);
                            next_level.push(e.dst_id);
                        }
                    }
                }
            }

            if direction == Direction::Up || direction == Direction::Both {
                let up = store::edges_to_dst(app.db.pool(), workspace, curr_id).await?;
                for e in up {
                    if nodes.len() >= 200 {
                        break;
                    }
                    let other_node = if e.src_kind == "connection" {
                        Some(LineageNode {
                            id: e.src_id.clone(),
                            kind: "connection".to_string(),
                            name: e.src_id.clone(),
                            path: format!("connection:{}", e.src_id),
                        })
                    } else if let Some(cached) = visible_cache.get(&e.src_id) {
                        cached.clone()
                    } else {
                        let looked_up =
                            match catalogs::target_in(app, workspace, org, &e.src_id).await {
                                Ok((entry, target)) => {
                                    if iam::visible(sides, &grants, &target)
                                        && iam::within_scope(identity, Privilege::Browse, &target)
                                    {
                                        let path = catalogs::display_path(app, org, &entry)
                                            .await
                                            .unwrap_or_else(|_| entry.name.clone());
                                        Some(LineageNode {
                                            id: entry.id.clone(),
                                            kind: entry.kind.as_str().to_string(),
                                            name: entry.name.clone(),
                                            path,
                                        })
                                    } else {
                                        None
                                    }
                                }
                                Err(_) => None,
                            };
                        visible_cache.insert(e.src_id.clone(), looked_up.clone());
                        looked_up
                    };

                    if let Some(node) = other_node {
                        let key = (
                            e.src_id.clone(),
                            e.dst_id.clone(),
                            e.via_kind.clone(),
                            e.via_id.clone(),
                        );
                        if !edge_keys.contains(&key) {
                            edge_keys.insert(key);
                            edges.push(LineageEdge {
                                src: e.src_id.clone(),
                                dst: e.dst_id,
                                via: LineageVia {
                                    kind: e.via_kind,
                                    id: e.via_id,
                                    name: e.via_name,
                                },
                                last_ms: e.at_ms,
                                count: e.count,
                            });
                        }
                        if !nodes.contains_key(&e.src_id) {
                            nodes.insert(e.src_id.clone(), node);
                            next_level.push(e.src_id);
                        }
                    }
                }
            }
        }
        current_level = next_level;
    }

    Ok(LineageGraph {
        nodes: nodes.into_values().collect(),
        edges,
    })
}
