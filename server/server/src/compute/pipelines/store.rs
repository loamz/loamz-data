//! Pipeline definitions and the runs their steps made.

use sqlx::{Any, Executor, Row};

use super::model::Definition;
use crate::kernel::{
    error::{Error, Result},
    now_ms,
};

pub async fn insert<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    id: &str,
    definition: &Definition,
) -> Result<()> {
    let body = serde_json::to_string(definition)
        .map_err(|_| Error::Internal("could not encode a pipeline".into()))?;
    sqlx::query("INSERT INTO pipeline_defs (securable_id, body, generation, updated_ms) VALUES ($1, $2, 1, $3)")
        .bind(id)
        .bind(body)
        .bind(now_ms())
        .execute(executor)
        .await?;
    Ok(())
}

/// Saves a new definition and returns its generation.
pub async fn replace(
    c: &mut sqlx::AnyConnection,
    id: &str,
    definition: &Definition,
) -> Result<i64> {
    let body = serde_json::to_string(definition)
        .map_err(|_| Error::Internal("could not encode a pipeline".into()))?;
    let done = sqlx::query("UPDATE pipeline_defs SET body = $2, generation = generation + 1, updated_ms = $3 WHERE securable_id = $1")
        .bind(id)
        .bind(body)
        .bind(now_ms())
        .execute(&mut *c)
        .await?;
    if done.rows_affected() == 0 {
        return Err(Error::NotFound("not found".into()));
    }
    Ok(
        sqlx::query_scalar("SELECT generation FROM pipeline_defs WHERE securable_id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?,
    )
}

pub async fn get<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    id: &str,
) -> Result<Option<(Definition, i64)>> {
    let Some(row) =
        sqlx::query("SELECT body, generation FROM pipeline_defs WHERE securable_id = $1")
            .bind(id)
            .fetch_optional(executor)
            .await?
    else {
        return Ok(None);
    };
    let body: String = row.try_get("body")?;
    let definition = serde_json::from_str(&body)
        .map_err(|_| Error::Internal("a saved pipeline is invalid".into()))?;
    Ok(Some((definition, row.try_get("generation")?)))
}

/// Every active pipeline of the server with its definition, for writing the files again after a start or a restore.
pub async fn all_active<'e, E: Executor<'e, Database = Any>>(
    executor: E,
) -> Result<Vec<(String, Definition)>> {
    let rows = sqlx::query(
        "SELECT d.securable_id, d.body FROM pipeline_defs d JOIN securables s ON s.id = d.securable_id WHERE s.kind = 'pipeline' AND s.state = 'active' ORDER BY d.securable_id",
    )
    .fetch_all(executor)
    .await?;
    rows.iter()
        .map(|r| {
            let body: String = r.try_get("body")?;
            let definition = serde_json::from_str(&body)
                .map_err(|_| Error::Internal("a saved pipeline is invalid".into()))?;
            Ok((r.try_get("securable_id")?, definition))
        })
        .collect()
}

/// A pipeline's place: the workspace and organization it belongs to, its owner and whether it is still active.
pub struct Place {
    pub workspace_id: String,
    pub org_id: String,
    pub owner: String,
    pub name: String,
    pub active: bool,
}

pub async fn place<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    id: &str,
) -> Result<Option<Place>> {
    let row = sqlx::query("SELECT workspace_id, org_id, owner, name, state FROM securables WHERE id = $1 AND kind = 'pipeline'")
        .bind(id)
        .fetch_optional(executor)
        .await?;
    row.map(|r| {
        Ok(Place {
            workspace_id: r.try_get("workspace_id")?,
            org_id: r.try_get("org_id")?,
            owner: r.try_get("owner")?,
            name: r.try_get("name")?,
            active: r.try_get::<String, _>("state")? == "active",
        })
    })
    .transpose()
}

/// The ids of the pipelines of a workspace, for the list of what a person may see.
pub async fn ids_in<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    workspace: &str,
) -> Result<Vec<String>> {
    let rows = sqlx::query("SELECT id FROM securables WHERE workspace_id = $1 AND kind = 'pipeline' AND state = 'active' ORDER BY id LIMIT 1000")
        .bind(workspace)
        .fetch_all(executor)
        .await?;
    rows.iter()
        .map(|r| r.try_get("id").map_err(Error::from))
        .collect()
}

pub async fn run_of_key<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    pipeline: &str,
    key: &str,
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT run_id FROM pipeline_step_runs WHERE pipeline_id = $1 AND run_key = $2",
    )
    .bind(pipeline)
    .bind(key)
    .fetch_optional(executor)
    .await?)
}

pub async fn record_run<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    pipeline: &str,
    key: &str,
    run: &str,
) -> Result<()> {
    sqlx::query("INSERT INTO pipeline_step_runs (pipeline_id, run_key, run_id, created_ms) VALUES ($1, $2, $3, $4)")
        .bind(pipeline)
        .bind(key)
        .bind(run)
        .bind(now_ms())
        .execute(executor)
        .await?;
    Ok(())
}

/// The files this step has taken up. A run that did not succeed gives its files back, so a retry reads them.
pub async fn seen_files(
    pool: &sqlx::AnyPool,
    pipeline: &str,
    step: &str,
) -> Result<std::collections::HashSet<(String, i64)>> {
    Ok(sqlx::query_as(
        "SELECT f.path, f.size FROM pipeline_ingest_files f LEFT JOIN runs r ON r.id = f.run_id \
         WHERE f.pipeline_id = $1 AND f.step = $2 AND (r.state IS NULL OR r.state NOT IN ('failed','cancelled','timed_out'))",
    )
    .bind(pipeline)
    .bind(step)
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect())
}

/// Record the dispatch and its file claims in the run's transaction.
pub async fn record_dispatch(
    conn: &mut sqlx::AnyConnection,
    dispatch: &crate::compute::service::PipelineRun<'_>,
    run: &str,
) -> Result<()> {
    let locked = sqlx::query("UPDATE pipeline_defs SET updated_ms = updated_ms WHERE securable_id = $1 AND EXISTS (SELECT 1 FROM securables WHERE id = $1 AND state = 'active')")
        .bind(dispatch.pipeline).execute(&mut *conn).await?;
    if locked.rows_affected() != 1 {
        return Err(Error::NotFound("no such pipeline".into()));
    }
    if run_of_key(&mut *conn, dispatch.pipeline, dispatch.key)
        .await?
        .is_some()
    {
        return Err(Error::Conflict(
            "the pipeline step was already queued".into(),
        ));
    }
    if !dispatch.files.is_empty() {
        let busy: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pipeline_ingest_files f JOIN runs r ON r.id = f.run_id WHERE f.pipeline_id = $1 AND f.step = $2 AND r.state IN ('queued','running')")
            .bind(dispatch.pipeline).bind(&dispatch.step.id).fetch_one(&mut *conn).await?;
        if busy != 0 {
            return Err(Error::Conflict(
                "this ingest step already has an active batch".into(),
            ));
        }
    }
    sqlx::query("DELETE FROM pipeline_ingest_files WHERE pipeline_id = $1 AND step = $2 AND run_id IN (SELECT id FROM runs WHERE state IN ('failed','cancelled','timed_out'))")
        .bind(dispatch.pipeline).bind(&dispatch.step.id).execute(&mut *conn).await?;
    for (path, size) in &dispatch.files {
        let result = sqlx::query("INSERT INTO pipeline_ingest_files (pipeline_id, step, path, size, run_id) VALUES ($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING")
            .bind(dispatch.pipeline).bind(&dispatch.step.id).bind(path).bind(size).bind(run).execute(&mut *conn).await?;
        if result.rows_affected() != 1 {
            return Err(Error::Conflict(
                "a file was already claimed; retry the step".into(),
            ));
        }
    }
    record_run(&mut *conn, dispatch.pipeline, dispatch.key, run).await?;
    if dispatch.step.kind == super::model::StepKind::Check {
        record_pending_check(
            &mut *conn,
            run,
            dispatch.pipeline,
            &dispatch.step.id,
            dispatch.key,
        )
        .await?;
    }
    Ok(())
}

/// Whether a run is one a step made, and of which pipeline: the only runs the step key may ask about.
pub async fn pipeline_of_run<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    run: &str,
) -> Result<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT pipeline_id FROM pipeline_step_runs WHERE run_id = $1")
            .bind(run)
            .fetch_optional(executor)
            .await?,
    )
}

pub struct PendingCheck {
    pub run_id: String,
    pub pipeline_id: String,
    pub step: String,
    pub run_key: String,
}

pub async fn record_pending_check<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    run_id: &str,
    pipeline: &str,
    step: &str,
    run_key: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO quality_pending (run_id, pipeline_id, step, run_key) VALUES ($1, $2, $3, $4)",
    )
    .bind(run_id)
    .bind(pipeline)
    .bind(step)
    .bind(run_key)
    .execute(executor)
    .await?;
    Ok(())
}

pub async fn get_pending_check<'e, E: Executor<'e, Database = Any>>(
    executor: E,
    run_id: &str,
) -> Result<Option<PendingCheck>> {
    let row = sqlx::query(
        "SELECT run_id, pipeline_id, step, run_key FROM quality_pending WHERE run_id = $1",
    )
    .bind(run_id)
    .fetch_optional(executor)
    .await?;
    row.map(|r| {
        Ok(PendingCheck {
            run_id: r.try_get("run_id")?,
            pipeline_id: r.try_get("pipeline_id")?,
            step: r.try_get("step")?,
            run_key: r.try_get("run_key")?,
        })
    })
    .transpose()
}

pub async fn finish_pending_check(
    c: &mut sqlx::AnyConnection,
    run_id: &str,
    pipeline: &str,
    step: &str,
    run_key: &str,
    passed: bool,
    value: &str,
) -> Result<()> {
    let now = now_ms();
    let id = crate::kernel::new_id();
    sqlx::query("DELETE FROM quality_pending WHERE run_id = $1")
        .bind(run_id)
        .execute(&mut *c)
        .await?;
    let already: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM quality_results WHERE pipeline_id = $1 AND run_key = $2",
    )
    .bind(pipeline)
    .bind(run_key)
    .fetch_one(&mut *c)
    .await?;
    if already == 0 {
        sqlx::query(
            "INSERT INTO quality_results (id, pipeline_id, step, run_key, passed, value, at_ms) VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(pipeline)
        .bind(step)
        .bind(run_key)
        .bind(i64::from(passed))
        .bind(value)
        .bind(now)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}
