//! Create, read and change endpoint definitions under catalog rights.

use super::{
    model::{Definition, validate},
    store,
};
use crate::{
    governance::{
        audit::{model::Who, service::Uow},
        catalogs::{
            model::{Draft, Kind, Securable},
            service as catalogs,
        },
        context::WsCtx,
        iam::service as iam,
    },
    kernel::{
        authz::Privilege,
        error::{Error, Result},
        state::App,
    },
};

pub async fn create(
    app: &App,
    ctx: &WsCtx,
    draft: Draft,
    definition: Definition,
) -> Result<Securable> {
    validate(&definition).map_err(|e| Error::Invalid(e.into()))?;
    catalogs::create_with(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        ctx.org(),
        &ctx.sides,
        draft,
        move |tx, entry| Box::pin(async move { store::insert(tx, &entry.id, &definition).await }),
    )
    .await
}

async fn endpoint(app: &App, ctx: &WsCtx, id: &str, privilege: Privilege) -> Result<Securable> {
    let (entry, target) = catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await?;
    if entry.kind != Kind::Endpoint {
        return Err(Error::NotFound("not found".into()));
    }
    iam::require(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        privilege,
        &target,
    )
    .await
    .map_err(|error| match error {
        Error::Denied(_) => Error::NotFound("not found".into()),
        other => other,
    })?;
    Ok(entry)
}

pub async fn get(app: &App, ctx: &WsCtx, id: &str) -> Result<(Securable, Definition)> {
    let entry = endpoint(app, ctx, id, Privilege::Select).await?;
    Ok((entry, store::get(app.db.pool(), id).await?))
}

pub async fn update(app: &App, ctx: &WsCtx, id: &str, definition: Definition) -> Result<()> {
    let entry = endpoint(app, ctx, id, Privilege::Modify).await?;
    validate(&definition).map_err(|e| Error::Invalid(e.into()))?;
    let mut uow = Uow::begin(app).await?;
    store::replace(&mut uow.tx, id, &definition).await?;
    uow.audit(
        ctx.org(),
        &Who::of(&ctx.identity),
        "serving.update",
        &format!("endpoint {}", entry.id),
        "ok",
    )
    .await?;
    uow.commit().await
}
