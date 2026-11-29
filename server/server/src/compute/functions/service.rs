//! Function creation and invocation use catalog governance and caller rights.

use super::{
    bind,
    model::{Definition, Language, ParameterType, validate},
    store,
};
use crate::{
    governance::{
        catalogs::{
            model::{Draft, Kind, Securable},
            service as catalogs,
        },
        context::WsCtx,
    },
    kernel::{
        error::{Error, Result},
        state::App,
    },
};
use serde_json::{Map, Value, json};

/// Creates a validated function and its catalog entry in one audited transaction.
pub async fn create(
    app: &App,
    ctx: &WsCtx,
    draft: Draft,
    definition: Definition,
) -> Result<Securable> {
    if draft.kind != Kind::Function {
        return Err(Error::Invalid("expected a function".into()));
    }
    validate(&definition).map_err(|why| Error::Invalid(why.into()))?;
    if definition.language == Language::Sql {
        let mut values = Map::new();
        for p in &definition.parameters {
            let sample = match p.kind {
                ParameterType::String => json!(""),
                ParameterType::Integer | ParameterType::Number => json!(0),
                ParameterType::Boolean => json!(false),
            };
            values.insert(p.name.clone(), sample);
        }
        bind::bind(&definition, &Value::Object(values)).map_err(Error::Invalid)?;
    }
    let description = definition.description.clone();
    let mut created = catalogs::create_with(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        ctx.org(),
        &ctx.sides,
        draft,
        move |tx, entry| {
            Box::pin(async move {
                sqlx::query(
                    "UPDATE securables SET description = $2, description_folded = $3 WHERE id = $1",
                )
                .bind(&entry.id)
                .bind(&definition.description)
                .bind(definition.description.to_lowercase())
                .execute(&mut *tx)
                .await?;
                store::insert(tx, &entry.id, &definition).await
            })
        },
    )
    .await?;
    created.description = Some(description);
    Ok(created)
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct FunctionTool {
    pub name: String,
    pub description: String,
    pub input_schema: FunctionInputSchema,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct FunctionInputSchema {
    #[serde(rename = "type")]
    kind: &'static str,
    properties: std::collections::BTreeMap<String, FunctionProperty>,
    required: Vec<String>,
    #[serde(rename = "additionalProperties")]
    additional_properties: bool,
}

#[derive(serde::Serialize, utoipa::ToSchema)]
struct FunctionProperty {
    #[serde(rename = "type")]
    kind: &'static str,
    description: String,
}

/// Callable functions visible to the caller; hidden and non-executable objects are omitted.
pub async fn list(app: &App, ctx: &WsCtx) -> Result<Vec<FunctionTool>> {
    use crate::{governance::iam::service as iam, kernel::authz::Privilege};
    let mut out = Vec::new();
    let mut after = String::new();
    loop {
        let ids = store::candidates(app, &ctx.workspace.id, &after).await?;
        if ids.is_empty() {
            break;
        }
        for id in &ids {
            let (entry, target) =
                match catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await {
                    Ok(pair) => pair,
                    Err(Error::NotFound(_)) => continue,
                    Err(error) => return Err(error),
                };
            if !iam::may(
                app,
                &ctx.identity,
                ctx.org(),
                &ctx.sides,
                Privilege::Execute,
                &target,
            )
            .await?
            {
                continue;
            }
            let Some(definition) = store::get(
                app.db.pool(),
                id,
                entry.description.as_deref().unwrap_or_default(),
            )
            .await?
            else {
                continue;
            };
            let (schema, _) =
                catalogs::target_in(app, &ctx.workspace.id, ctx.org(), &entry.parent_id).await?;
            let (catalog, _) =
                catalogs::target_in(app, &ctx.workspace.id, ctx.org(), &schema.parent_id).await?;
            let mut properties = std::collections::BTreeMap::new();
            let mut required = Vec::new();
            for p in &definition.parameters {
                let kind = match p.kind {
                    ParameterType::String => "string",
                    ParameterType::Integer => "integer",
                    ParameterType::Number => "number",
                    ParameterType::Boolean => "boolean",
                };
                properties.insert(
                    p.name.clone(),
                    FunctionProperty {
                        kind,
                        description: p.description.clone(),
                    },
                );
                if p.required {
                    required.push(p.name.clone());
                }
            }
            out.push(FunctionTool {
                name: format!("{}.{}.{}", catalog.name, schema.name, entry.name),
                description: definition.description,
                input_schema: FunctionInputSchema {
                    kind: "object",
                    properties,
                    required,
                    additional_properties: false,
                },
            });
            if out.len() == 200 {
                return Ok(out);
            }
        }
        after = ids.last().cloned().unwrap_or_default();
        if ids.len() < 200 {
            break;
        }
    }
    Ok(out)
}

/// A checked call, ready for the normal caller-scoped compute submission path.
pub struct Prepared {
    pub definition: Definition,
    pub sql: Option<String>,
    pub volume_ids: Vec<String>,
    pub argument_names: Vec<String>,
}

/// Checks the function and its arguments before scheduling anything.
pub async fn prepare(app: &App, ctx: &WsCtx, id: &str, arguments: &Value) -> Result<Prepared> {
    use crate::{governance::iam::service as iam, kernel::authz::Privilege};
    let missing = || Error::NotFound("not found".into());
    let (entry, target) = catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await?;
    if entry.kind != Kind::Function {
        return Err(missing());
    }
    iam::require(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Execute,
        &target,
    )
    .await
    .map_err(|e| match e {
        Error::Denied(_) => missing(),
        other => other,
    })?;
    let definition = store::get(
        app.db.pool(),
        id,
        entry.description.as_deref().unwrap_or_default(),
    )
    .await?
    .ok_or_else(missing)?;
    super::model::validate_arguments(&definition, arguments)
        .map_err(|e| Error::Invalid(e.into()))?;
    let mut volumes = Vec::new();
    for name in &definition.reads {
        let path = name.split('.').map(str::to_owned).collect::<Vec<_>>();
        let (volume, target) = catalogs::resolve(app, &ctx.workspace.id, ctx.org(), &path).await?;
        if volume.kind != Kind::Volume {
            return Err(missing());
        }
        iam::require(
            app,
            &ctx.identity,
            ctx.org(),
            &ctx.sides,
            Privilege::ReadVolume,
            &target,
        )
        .await
        .map_err(|e| match e {
            Error::Denied(_) => missing(),
            other => other,
        })?;
        volumes.push(volume.id);
    }
    let sql = if definition.language == Language::Sql {
        Some(bind::bind(&definition, arguments).map_err(Error::Invalid)?)
    } else {
        None
    };
    let names = arguments
        .as_object()
        .ok_or_else(|| Error::Invalid("arguments must be an object".into()))?
        .keys()
        .cloned()
        .collect();
    Ok(Prepared {
        definition,
        sql,
        volume_ids: volumes,
        argument_names: names,
    })
}

/// Submit the prepared work through the same authorization and queue as ordinary SQL and jobs.
pub async fn submit(
    app: &App,
    ctx: &WsCtx,
    id: &str,
    arguments: &Value,
) -> Result<crate::compute::model::Run> {
    use crate::compute::service::{self as compute, Ctx, FunctionCall, JobRequest, SqlRequest};
    let prepared = prepare(app, ctx, id, arguments).await?;
    let run_ctx = Ctx {
        identity: &ctx.identity,
        workspace: &ctx.workspace,
        standing: ctx.standing,
        sides: &ctx.sides,

        pipeline_run: None,
        function_call: Some(FunctionCall {
            id,
            argument_names: &prepared.argument_names,
            arguments,
        }),
    };
    match prepared.definition.language {
        Language::Sql => {
            let sql = prepared
                .sql
                .ok_or_else(|| Error::Internal("missing bound SQL".into()))?;
            compute::submit_sql(
                app,
                &run_ctx,
                SqlRequest {
                    sql,
                    limit: None,
                    target: None,
                    export: false,
                    save: None,
                    idempotency_key: None,
                },
            )
            .await
        }
        Language::Python => {
            compute::submit_job(
                app,
                &run_ctx,
                JobRequest {
                    title: "Function".into(),
                    script: prepared.definition.body,
                    file: None,
                    inputs: vec![],
                    reads: prepared.volume_ids,
                    python_path: vec![],
                    secrets: vec![],
                    connections: vec![],
                    commit: None,
                    output: String::new(),
                    table_writes: vec![],
                    fetch: None,
                    features: None,
                    target: None,
                    memory_mb: None,
                    cpu_millis: None,
                    timeout_s: Some(60),
                },
            )
            .await
        }
    }
}
