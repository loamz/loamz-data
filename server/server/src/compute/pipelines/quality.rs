//! Quality checks and results for tables (proposal 0019).
//! Checks that name a table in their statement, with their latest result and recent history.

#![allow(clippy::too_many_lines)]

use axum::{Json, extract::State};
use serde::Serialize;
use sqlx::Row;
use utoipa::{OpenApi, ToSchema};

use super::{
    model::{Expect, OnFail, StepKind},
    store,
};
use crate::{
    compute::{service as compute, sql},
    governance::{
        catalogs::{model::Kind, service as catalogs},
        context::WsCtx,
        iam::service as iam,
    },
    kernel::{
        authz::Privilege,
        error::{Error, Result},
        http::Routes,
        openapi::Problem,
        state::Shared,
    },
};

#[derive(Serialize, ToSchema)]
pub struct TableQuality {
    table_id: String,
    checks: Vec<QualityCheck>,
    history: Vec<QualityHistory>,
}

#[derive(Serialize, ToSchema)]
struct QualityCheck {
    pipeline_id: String,
    pipeline_name: String,
    step_id: String,
    sql: String,
    #[schema(required = true)]
    expect: Option<Expect>,
    on_fail: OnFail,
    #[schema(required = true)]
    latest: Option<QualityResult>,
}

#[derive(Serialize, ToSchema)]
struct QualityResult {
    run_key: String,
    passed: bool,
    value: String,
    at_ms: i64,
}

#[derive(Serialize, ToSchema)]
struct QualityHistory {
    pipeline_id: String,
    pipeline_name: String,
    step_id: String,
    #[serde(flatten)]
    result: QualityResult,
}

#[utoipa::path(
    get, path = "/api/v1/workspaces/{ws}/tables/{id}/quality", operation_id = "pipelines_table_quality", tag = "pipelines", params(("ws" = String, Path), ("id" = String, Path)),
    summary = "Quality checks that name this table with their latest result and history",
    responses((status = 200, description = "Quality checks and run history", body = TableQuality), (status = 404, description = "Not found", body = Problem, content_type = "application/problem+json"))
)]
async fn table_quality(State(app): State<Shared>, ctx: WsCtx) -> Result<Json<TableQuality>> {
    let id = ctx
        .params
        .get("id")
        .ok_or_else(|| Error::NotFound("not found".into()))?;

    // Must be an active table in this workspace, and caller must have SELECT privilege.
    let (entry, target) = catalogs::target_in(&app, &ctx.workspace.id, ctx.org(), id).await?;
    if entry.kind != Kind::Table {
        return Err(Error::NotFound("not found".into()));
    }
    iam::require(
        &app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Select,
        &target,
    )
    .await?;

    // Determine the 3-part relation for this table: [catalog, schema, table]
    let schema_entry = catalogs::target_in(&app, &ctx.workspace.id, ctx.org(), &entry.parent_id)
        .await?
        .0;
    let catalog_entry =
        catalogs::target_in(&app, &ctx.workspace.id, ctx.org(), &schema_entry.parent_id)
            .await?
            .0;
    let table_rel: sql::Relation = [
        catalog_entry.name.to_lowercase(),
        schema_entry.name.to_lowercase(),
        entry.name.to_lowercase(),
    ];

    // Find all active pipelines in this workspace
    let pipeline_rows = sqlx::query(
        "SELECT id, name FROM securables WHERE workspace_id = $1 AND kind = 'pipeline' AND state = 'active' ORDER BY name",
    )
    .bind(&ctx.workspace.id)
    .fetch_all(app.db.pool())
    .await?;

    // A check's statement and values are data: shown only to someone who may see its pipeline and read everything it asks.
    let mut matched_checks = Vec::new();
    for row in &pipeline_rows {
        let p_id: String = row.try_get("id")?;
        let p_name: String = row.try_get("name")?;
        let (_, pipeline) = catalogs::target_in(&app, &ctx.workspace.id, ctx.org(), &p_id).await?;
        if !iam::may(
            &app,
            &ctx.identity,
            ctx.org(),
            &ctx.sides,
            Privilege::Select,
            &pipeline,
        )
        .await?
        {
            continue;
        }
        if let Some((definition, _)) = store::get(app.db.pool(), &p_id).await? {
            for step in &definition.steps {
                if step.kind == StepKind::Check
                    && let Ok(analysis) = sql::analyze(&step.sql)
                    && analysis.relations.iter().any(|rel| rel == &table_rel)
                    && compute::may_read_all(
                        &app,
                        &ctx.identity,
                        &ctx.workspace.id,
                        ctx.org(),
                        &ctx.sides,
                        &step.sql,
                    )
                    .await?
                {
                    matched_checks.push((p_id.clone(), p_name.clone(), step.clone()));
                }
            }
        }
    }

    let mut checks = Vec::new();
    let mut all_history = Vec::new();

    for (p_id, p_name, step) in &matched_checks {
        // Evaluate any pending check runs that have reached terminal state
        let pending_runs: Vec<String> = sqlx::query_scalar(
            "SELECT run_id FROM quality_pending WHERE pipeline_id = $1 AND step = $2",
        )
        .bind(p_id)
        .bind(&step.id)
        .fetch_all(app.db.pool())
        .await?;
        for run_id in pending_runs {
            let _ = super::service::evaluate_check(&app, &run_id).await;
        }

        // Latest result for this check
        let latest_row = sqlx::query(
            "SELECT run_key, passed, value, at_ms FROM quality_results WHERE pipeline_id = $1 AND step = $2 ORDER BY at_ms DESC, id DESC LIMIT 1",
        )
        .bind(p_id)
        .bind(&step.id)
        .fetch_optional(app.db.pool())
        .await?;

        let latest = latest_row.map(|r| {
            let passed: i64 = r.try_get("passed").unwrap_or(0);
            QualityResult {
                run_key: r.try_get("run_key").unwrap_or_default(),
                passed: passed != 0,
                value: r.try_get("value").unwrap_or_default(),
                at_ms: r.try_get("at_ms").unwrap_or(0),
            }
        });

        checks.push(QualityCheck {
            pipeline_id: p_id.clone(),
            pipeline_name: p_name.clone(),
            step_id: step.id.clone(),
            sql: step.sql.clone(),
            expect: step.expect.clone(),
            on_fail: step.on_fail.unwrap_or_default(),
            latest,
        });

        // History rows for this check (up to 30)
        let hist_rows = sqlx::query(
            "SELECT run_key, passed, value, at_ms FROM quality_results WHERE pipeline_id = $1 AND step = $2 ORDER BY at_ms DESC, id DESC LIMIT 30",
        )
        .bind(p_id)
        .bind(&step.id)
        .fetch_all(app.db.pool())
        .await?;

        for hr in hist_rows {
            let passed: i64 = hr.try_get("passed").unwrap_or(0);
            let at_ms: i64 = hr.try_get("at_ms").unwrap_or(0);
            all_history.push(QualityHistory {
                pipeline_id: p_id.clone(),
                pipeline_name: p_name.clone(),
                step_id: step.id.clone(),
                result: QualityResult {
                    run_key: hr.try_get("run_key").unwrap_or_default(),
                    passed: passed != 0,
                    value: hr.try_get("value").unwrap_or_default(),
                    at_ms,
                },
            });
        }
    }

    all_history.sort_by_key(|item| std::cmp::Reverse(item.result.at_ms));
    all_history.truncate(30);

    Ok(Json(TableQuality {
        table_id: id.clone(),
        checks,
        history: all_history,
    }))
}

#[must_use]
pub fn routes() -> Routes {
    Routes::new().get("/api/v1/workspaces/{ws}/tables/{id}/quality", table_quality)
}

/// This area's part of the `OpenAPI` document.
#[derive(OpenApi)]
#[openapi(paths(table_quality), components(schemas(Problem)))]
pub struct Doc;
