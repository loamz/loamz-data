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

/// Callable functions visible to the caller; hidden and non-executable objects are omitted.
pub async fn list(app: &App, ctx: &WsCtx) -> Result<Vec<Value>> {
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
            let mut properties = serde_json::Map::new();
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
                    json!({"type":kind, "description":p.description}),
                );
                if p.required {
                    required.push(p.name.clone());
                }
            }
            out.push(json!({"name": format!("{}.{}.{}", catalog.name, schema.name, entry.name), "description":definition.description, "input_schema": {"type":"object", "properties":properties, "required":required, "additionalProperties":false}}));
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
