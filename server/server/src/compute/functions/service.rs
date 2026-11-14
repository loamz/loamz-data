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
