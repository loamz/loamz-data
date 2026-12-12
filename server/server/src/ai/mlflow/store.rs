//! Which `MLflow` objects belong to which workspace and securable. `MLflow`'s own ids mean nothing here until they are in this table, so
//! a guessed id from another workspace finds nothing.

use sqlx::{Any, Executor, Row};

use crate::kernel::error::Result;

/// Remembers an `MLflow` object: `kind` is `experiment` (the securable is the experiment's own) or `run` (the securable is its experiment's).
pub async fn insert<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    kind: &str,
    upstream_id: &str,
    securable_id: &str,
    created_by: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO mlflow_objects (workspace_id, kind, upstream_id, securable_id, created_by) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(workspace)
    .bind(kind)
    .bind(upstream_id)
    .bind(securable_id)
    .bind(created_by)
    .execute(e)
    .await?;
    Ok(())
}

/// Remembers an object only if it is new; says whether it was (a second batch of spans for a trace is not).
pub async fn insert_new<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    kind: &str,
    upstream_id: &str,
    securable_id: &str,
    created_by: &str,
) -> Result<bool> {
    let done = sqlx::query(
        "INSERT INTO mlflow_objects (workspace_id, kind, upstream_id, securable_id, created_by) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (workspace_id, kind, upstream_id) DO NOTHING",
    )
    .bind(workspace)
    .bind(kind)
    .bind(upstream_id)
    .bind(securable_id)
    .bind(created_by)
    .execute(e)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// The securable an `MLflow` object of this workspace belongs to.
pub async fn securable_of<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    kind: &str,
    upstream_id: &str,
) -> Result<Option<String>> {
    let row = sqlx::query(
        "SELECT securable_id FROM mlflow_objects WHERE workspace_id = $1 AND kind = $2 AND upstream_id = $3",
    )
    .bind(workspace)
    .bind(kind)
    .bind(upstream_id)
    .fetch_optional(e)
    .await?;
    Ok(match row {
        Some(r) => Some(r.try_get::<String, _>("securable_id")?),
        None => None,
    })
}

/// `MLflow`'s id for a securable (an experiment), if it has one.
pub async fn upstream_of<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    kind: &str,
    securable_id: &str,
) -> Result<Option<String>> {
    let row = sqlx::query(
        "SELECT upstream_id FROM mlflow_objects WHERE workspace_id = $1 AND kind = $2 AND securable_id = $3",
    )
    .bind(workspace)
    .bind(kind)
    .bind(securable_id)
    .fetch_optional(e)
    .await?;
    Ok(match row {
        Some(r) => Some(r.try_get::<String, _>("upstream_id")?),
        None => None,
    })
}

/// Everything `MLflow`-side that belongs to a securable: its experiment or model, and the runs inside an experiment.
pub async fn of_securable<'e, E: Executor<'e, Database = Any>>(
    e: E,
    securable_id: &str,
) -> Result<Vec<(String, String)>> {
    let rows = sqlx::query("SELECT kind, upstream_id FROM mlflow_objects WHERE securable_id = $1")
        .bind(securable_id)
        .fetch_all(e)
        .await?;
    rows.iter()
        .map(|r| {
            Ok((
                r.try_get::<String, _>("kind")?,
                r.try_get::<String, _>("upstream_id")?,
            ))
        })
        .collect()
}

/// Forgets them.
pub async fn forget_securable<'e, E: Executor<'e, Database = Any>>(
    e: E,
    securable_id: &str,
) -> Result<()> {
    sqlx::query("DELETE FROM mlflow_objects WHERE securable_id = $1")
        .bind(securable_id)
        .execute(e)
        .await?;
    Ok(())
}

/// One upload that is on its way: its bytes count against the run's quota until it finishes or expires.
#[derive(Clone, Debug)]
pub struct Upload {
    pub id: String,
    pub org_id: String,
    pub workspace_id: String,
    pub run_id: String,
    pub path: String,
    pub folder: String,
    pub temp: String,
    pub bytes: i64,
    pub state: String,
    pub by_whom: String,
}

const UPLOAD: &str = "id, org_id, workspace_id, run_id, path, folder, temp, bytes, state, by_whom";

fn upload_of(r: &sqlx::any::AnyRow) -> Result<Upload> {
    Ok(Upload {
        id: r.try_get("id")?,
        org_id: r.try_get("org_id")?,
        workspace_id: r.try_get("workspace_id")?,
        run_id: r.try_get("run_id")?,
        path: r.try_get("path")?,
        folder: r.try_get("folder")?,
        temp: r.try_get("temp")?,
        bytes: r.try_get("bytes")?,
        state: r.try_get("state")?,
        by_whom: r.try_get("by_whom")?,
    })
}

/// Takes the run's row for this transaction, so two servers checking its quota at once take turns.
pub async fn lock_run(
    conn: &mut sqlx::AnyConnection,
    workspace: &str,
    run_id: &str,
) -> Result<bool> {
    let done = sqlx::query(
        "UPDATE mlflow_objects SET created_by = created_by WHERE workspace_id = $1 AND kind IN ('run', 'trace', 'logged_model') AND upstream_id = $2",
    )
    .bind(workspace)
    .bind(run_id)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// What a run holds: files, and bytes, counting the uploads that are on their way.
pub async fn usage(
    conn: &mut sqlx::AnyConnection,
    workspace: &str,
    run_id: &str,
) -> Result<(i64, i64, i64)> {
    let kept = sqlx::query(
        "SELECT COUNT(*) AS n, CAST(COALESCE(SUM(bytes), 0) AS BIGINT) AS b FROM mlflow_artifacts WHERE workspace_id = $1 AND run_id = $2",
    )
    .bind(workspace)
    .bind(run_id)
    .fetch_one(&mut *conn)
    .await?;
    let coming = sqlx::query(
        "SELECT COUNT(*) AS n, CAST(COALESCE(SUM(bytes), 0) AS BIGINT) AS b FROM mlflow_uploads WHERE workspace_id = $1 AND run_id = $2",
    )
    .bind(workspace)
    .bind(run_id)
    .fetch_one(&mut *conn)
    .await?;
    let (kn, kb): (i64, i64) = (kept.try_get("n")?, kept.try_get("b")?);
    let (cn, cb): (i64, i64) = (coming.try_get("n")?, coming.try_get("b")?);
    Ok((kn + cn, kb + cb, cn))
}

pub async fn insert_upload(
    conn: &mut sqlx::AnyConnection,
    u: &Upload,
    now: i64,
    until: i64,
) -> Result<()> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO mlflow_uploads ({UPLOAD}, created_ms, expires_ms) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"
    )))
    .bind(&u.id)
    .bind(&u.org_id)
    .bind(&u.workspace_id)
    .bind(&u.run_id)
    .bind(&u.path)
    .bind(&u.folder)
    .bind(&u.temp)
    .bind(u.bytes)
    .bind(&u.state)
    .bind(&u.by_whom)
    .bind(now)
    .bind(until)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn set_upload_state<'e, E: Executor<'e, Database = Any>>(
    e: E,
    id: &str,
    state: &str,
    until: i64,
) -> Result<()> {
    sqlx::query("UPDATE mlflow_uploads SET state = $2, expires_ms = $3 WHERE id = $1")
        .bind(id)
        .bind(state)
        .bind(until)
        .execute(e)
        .await?;
    Ok(())
}

pub async fn delete_upload<'e, E: Executor<'e, Database = Any>>(e: E, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM mlflow_uploads WHERE id = $1")
        .bind(id)
        .execute(e)
        .await?;
    Ok(())
}

/// Uploads that were not finished by their time.
pub async fn expired_uploads<'e, E: Executor<'e, Database = Any>>(
    e: E,
    now: i64,
) -> Result<Vec<Upload>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {UPLOAD} FROM mlflow_uploads WHERE expires_ms < $1 ORDER BY created_ms LIMIT 50"
    )))
    .bind(now)
    .fetch_all(e)
    .await?;
    rows.iter().map(upload_of).collect()
}

/// Every upload still on its way for these runs.
pub async fn uploads_of_run<'e, E: Executor<'e, Database = Any>>(
    e: E,
    run_id: &str,
) -> Result<Vec<Upload>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {UPLOAD} FROM mlflow_uploads WHERE run_id = $1"
    )))
    .bind(run_id)
    .fetch_all(e)
    .await?;
    rows.iter().map(upload_of).collect()
}

/// A completed file: records it, replacing what was there under the same path.
pub async fn put_artifact(
    conn: &mut sqlx::AnyConnection,
    u: &Upload,
    key: &str,
    now: i64,
) -> Result<()> {
    sqlx::query(
        "DELETE FROM mlflow_artifacts WHERE workspace_id = $1 AND run_id = $2 AND path = $3",
    )
    .bind(&u.workspace_id)
    .bind(&u.run_id)
    .bind(&u.path)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO mlflow_artifacts (workspace_id, run_id, path, folder, key, bytes, updated_ms) VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(&u.workspace_id)
    .bind(&u.run_id)
    .bind(&u.path)
    .bind(&u.folder)
    .bind(key)
    .bind(u.bytes)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(())
}

/// A file as the listing and the cleanup know it.
#[derive(Clone, Debug)]
pub struct Artifact {
    pub path: String,
    pub folder: String,
    pub key: String,
    pub bytes: i64,
}

fn artifact_of(r: &sqlx::any::AnyRow) -> Result<Artifact> {
    Ok(Artifact {
        path: r.try_get("path")?,
        folder: r.try_get("folder")?,
        key: r.try_get("key")?,
        bytes: r.try_get("bytes")?,
    })
}

/// The files of a run under a folder (`""` is all of them), with the file named exactly by `under` counted too.
pub async fn artifacts_under<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    run_id: &str,
    under: &str,
) -> Result<Vec<Artifact>> {
    let like = format!(
        "{}/%",
        under
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let rows = sqlx::query(
        "SELECT path, folder, key, bytes FROM mlflow_artifacts WHERE workspace_id = $1 AND run_id = $2 AND ($3 = '' OR path = $3 OR path LIKE $4 ESCAPE '\\') ORDER BY path",
    )
    .bind(workspace)
    .bind(run_id)
    .bind(under)
    .bind(like)
    .fetch_all(e)
    .await?;
    rows.iter().map(artifact_of).collect()
}

/// Every file of a run, in any workspace: for forgetting a securable.
pub async fn artifacts_of_run<'e, E: Executor<'e, Database = Any>>(
    e: E,
    run_id: &str,
) -> Result<Vec<Artifact>> {
    let rows =
        sqlx::query("SELECT path, folder, key, bytes FROM mlflow_artifacts WHERE run_id = $1")
            .bind(run_id)
            .fetch_all(e)
            .await?;
    rows.iter().map(artifact_of).collect()
}

pub async fn delete_artifact(
    conn: &mut sqlx::AnyConnection,
    workspace: &str,
    run_id: &str,
    path: &str,
) -> Result<()> {
    sqlx::query(
        "DELETE FROM mlflow_artifacts WHERE workspace_id = $1 AND run_id = $2 AND path = $3",
    )
    .bind(workspace)
    .bind(run_id)
    .bind(path)
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn delete_artifacts_of_run(e: &sqlx::AnyPool, run_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM mlflow_artifacts WHERE run_id = $1")
        .bind(run_id)
        .execute(e)
        .await?;
    sqlx::query("DELETE FROM mlflow_uploads WHERE run_id = $1")
        .bind(run_id)
        .execute(e)
        .await?;
    Ok(())
}

/// Whether an upload of this name is already on its way.
pub async fn uploading(
    conn: &mut sqlx::AnyConnection,
    workspace: &str,
    run_id: &str,
    path: &str,
) -> Result<bool> {
    let row = sqlx::query(
        "SELECT id FROM mlflow_uploads WHERE workspace_id = $1 AND run_id = $2 AND path = $3",
    )
    .bind(workspace)
    .bind(run_id)
    .bind(path)
    .fetch_optional(conn)
    .await?;
    Ok(row.is_some())
}

/// The marker a logged model gets when it is finalized READY: from then its files no longer change (it is a row of its own, so the check
/// and the upload's reservation take turns on the model's row, which both lock first).
pub const MODEL_READY: &str = "logged_model_ready";

/// The marker of a model that is being deleted: it takes no files and cannot be finished, and deleting it again finishes the job.
pub const MODEL_DELETING: &str = "logged_model_deleting";

/// Whether a logged model is being deleted.
pub async fn model_is_deleting<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    model_id: &str,
) -> Result<bool> {
    Ok(securable_of(e, workspace, MODEL_DELETING, model_id)
        .await?
        .is_some())
}

/// Whether a logged model is finalized READY.
pub async fn model_is_ready<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    model_id: &str,
) -> Result<bool> {
    Ok(securable_of(e, workspace, MODEL_READY, model_id)
        .await?
        .is_some())
}

/// Takes away a logged model: its files' rows, and what the map holds for it.
pub async fn forget_model(
    conn: &mut sqlx::AnyConnection,
    workspace: &str,
    model_id: &str,
) -> Result<()> {
    sqlx::query("DELETE FROM mlflow_artifacts WHERE workspace_id = $1 AND run_id = $2")
        .bind(workspace)
        .bind(model_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "DELETE FROM mlflow_objects WHERE workspace_id = $1 AND kind IN ('logged_model', 'logged_model_ready', 'logged_model_deleting') AND upstream_id = $2",
    )
    .bind(workspace)
    .bind(model_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Who made an `MLflow` object of this workspace.
pub async fn created_by<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    kind: &str,
    upstream_id: &str,
) -> Result<Option<String>> {
    let row = sqlx::query(
        "SELECT created_by FROM mlflow_objects WHERE workspace_id = $1 AND kind = $2 AND upstream_id = $3",
    )
    .bind(workspace)
    .bind(kind)
    .bind(upstream_id)
    .fetch_optional(e)
    .await?;
    Ok(match row {
        Some(r) => Some(r.try_get::<String, _>("created_by")?),
        None => None,
    })
}

/// Forgets one object.
pub async fn forget_object<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
    kind: &str,
    upstream_id: &str,
) -> Result<()> {
    sqlx::query(
        "DELETE FROM mlflow_objects WHERE workspace_id = $1 AND kind = $2 AND upstream_id = $3",
    )
    .bind(workspace)
    .bind(kind)
    .bind(upstream_id)
    .execute(e)
    .await?;
    Ok(())
}

/// The workspace a catalog object's `MLflow` rows belong to (they all share one).
pub async fn workspace_of_securable<'e, E: Executor<'e, Database = Any>>(
    e: E,
    securable_id: &str,
) -> Result<Option<String>> {
    let row =
        sqlx::query("SELECT workspace_id FROM mlflow_objects WHERE securable_id = $1 LIMIT 1")
            .bind(securable_id)
            .fetch_optional(e)
            .await?;
    Ok(match row {
        Some(r) => Some(r.try_get::<String, _>("workspace_id")?),
        None => None,
    })
}

/// Everything of a workspace that is a catalog object in `MLflow` too: experiments, and registered models (which are models or prompts in the
/// catalog). As `(kind, upstream id, securable id)`.
pub async fn objects_of_workspace<'e, E: Executor<'e, Database = Any>>(
    e: E,
    workspace: &str,
) -> Result<Vec<(String, String, String)>> {
    let rows = sqlx::query(
        "SELECT kind, upstream_id, securable_id FROM mlflow_objects WHERE workspace_id = $1 AND kind IN ('experiment', 'model')",
    )
    .bind(workspace)
    .fetch_all(e)
    .await?;
    rows.iter()
        .map(|r| {
            Ok((
                r.try_get::<String, _>("kind")?,
                r.try_get::<String, _>("upstream_id")?,
                r.try_get::<String, _>("securable_id")?,
            ))
        })
        .collect()
}
