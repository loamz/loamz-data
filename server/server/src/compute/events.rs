//! The event feed of a workspace: what happened (a run finished or failed, a table was committed, a file arrived), for what reacts to it. An automation of Loamz
//! Agents reads it as its own service principal, so it is told only about what that principal may see: a run's events by the rule that lets someone see the run
//! (a workspace admin, or whoever it was for), a table's by SELECT on it, a volume's by READ on it. Everything else is as if it never happened. A reader
//! never sees what it did itself (an automation must not wake on its own writes).
//!
//! `GET /api/v1/workspaces/{ws}/events?after=<cursor>&kinds=a,b&limit=50` answers `{items, next}`, oldest first; `?latest=true` answers the cursor of now.

use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;

use super::{api::ctx, service};
use crate::{
    governance::{catalogs, context::WsCtx, iam},
    kernel::{
        authz::Privilege,
        error::{Error, Result},
        http::Routes,
        state::Shared,
    },
};

/// What a workspace's feed carries.
const KINDS: [&str; 4] = [
    "run.succeeded",
    "run.failed",
    "table.committed",
    "file.arrived",
];
const DEFAULT_LIMIT: i64 = 50;
const MAX_LIMIT: i64 = 100;

#[derive(Deserialize)]
struct Params {
    after: Option<String>,
    kinds: Option<String>,
    limit: Option<i64>,
    latest: Option<bool>,
}

fn cursor(ms: i64, id: &str) -> String {
    format!("{ms}:{id}")
}

fn parse_cursor(c: &str) -> Result<(i64, String)> {
    if c.is_empty() {
        return Ok((0, String::new()));
    }
    let bad = || Error::Invalid("after is a cursor taken from an earlier answer".into());
    let (ms, id) = c.split_once(':').ok_or_else(bad)?;
    Ok((ms.parse().map_err(|_| bad())?, id.to_owned()))
}

async fn feed(State(app): State<Shared>, c: WsCtx, Query(p): Query<Params>) -> Result<Json<Value>> {
    let workspace = c.workspace.id.as_str();
    if p.latest == Some(true) {
        let row = sqlx::query("SELECT created_ms, id FROM workspace_events WHERE workspace_id = $1 ORDER BY created_ms DESC, id DESC LIMIT 1")
            .bind(workspace)
            .fetch_optional(app.db.pool())
            .await?;
        let next = match row {
            Some(r) => cursor(r.try_get("created_ms")?, &r.try_get::<String, _>("id")?),
            None => cursor(0, ""),
        };
        return Ok(Json(json!({"items": [], "next": next})));
    }
    let after = p.after.unwrap_or_default();
    let (after_ms, after_id) = parse_cursor(&after)?;
    let kinds: Vec<&str> = match p.kinds.as_deref().filter(|k| !k.is_empty()) {
        Some(list) => list
            .split(',')
            .map(|k| {
                KINDS
                    .iter()
                    .find(|known| **known == k)
                    .copied()
                    .ok_or_else(|| Error::Invalid("unknown event kind".into()))
            })
            .collect::<Result<_>>()?,
        None => KINDS.to_vec(),
    };
    let limit = p.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let marks = (0..kinds.len())
        .map(|i| format!("${}", i + 5))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT id, created_ms, kind, subject_type, subject_id, subject_name, actor, detail FROM workspace_events \
         WHERE workspace_id = $1 AND (created_ms > $2 OR (created_ms = $2 AND id > $3)) AND kind IN ({marks}) \
         ORDER BY created_ms, id LIMIT $4"
    );
    let mut query = sqlx::query(&sql)
        .bind(workspace)
        .bind(after_ms)
        .bind(&after_id)
        .bind(limit);
    for k in &kinds {
        query = query.bind(*k);
    }
    let rows = query.fetch_all(app.db.pool()).await?;
    let mut items = Vec::new();
    let mut next = after;
    for r in &rows {
        let id: String = r.try_get("id")?;
        let ms: i64 = r.try_get("created_ms")?;
        next = cursor(ms, &id);
        let (kind, subject_type, subject_id): (String, String, String) = (
            r.try_get("kind")?,
            r.try_get("subject_type")?,
            r.try_get("subject_id")?,
        );
        let actor: String = r.try_get("actor")?;
        if actor == c.identity.subject || !may_see(&app, &c, &subject_type, &subject_id).await {
            continue;
        }
        items.push(json!({
            "id": id,
            "ts_ms": ms,
            "kind": kind,
            "subject": {"type": subject_type, "id": subject_id, "name": r.try_get::<String, _>("subject_name")?},
            "detail": r.try_get::<String, _>("detail")?,
        }));
    }
    Ok(Json(json!({"items": items, "next": next})))
}

/// Whether the caller may see what an event is about. An unknown kind of subject, an object that is gone and an error are all "no".
async fn may_see(app: &Shared, c: &WsCtx, subject_type: &str, subject_id: &str) -> bool {
    match subject_type {
        "run" => service::get(app, &ctx(c), subject_id).await.is_ok(),
        "table" | "volume" => {
            let Ok((_, target)) =
                catalogs::service::target_in(app, &c.workspace.id, &c.workspace.org_id, subject_id)
                    .await
            else {
                return false;
            };
            let need = if subject_type == "table" {
                Privilege::Select
            } else {
                Privilege::ReadVolume
            };
            iam::service::may(
                app,
                &c.identity,
                &c.workspace.org_id,
                &c.sides,
                need,
                &target,
            )
            .await
            .unwrap_or(false)
        }
        _ => false,
    }
}

pub fn routes() -> Routes {
    Routes::new().get("/api/v1/workspaces/{ws}/events", feed)
}
