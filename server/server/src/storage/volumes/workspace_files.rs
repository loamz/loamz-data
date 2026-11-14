//! The places a workspace keeps code (proposal 0010): the reserved catalog `workspace`, its schema `files`, the volume `shared` that every member
//! of the workspace may read and write, and one volume `home_<id>` per person that only they reach.
//!
//! Made on first use and safe to repeat. The catalog, the schema and `shared` belong to the system (nobody a person could be), so no one
//! inherits power over the rest from owning them; each member is given just `USE` on the catalog and schema and read and write on
//! `shared`. A person owns their home. Account admins are the metastore's admins and reach everything in their organization, as they do
//! everywhere. An admin narrows `shared` for a member by taking their grant away and giving the reader role back; a member who can still
//! read it is never given more again. To take a person out altogether, unassign them from the workspace.

use super::{
    model::{FILES, SHARED, SYSTEM_OWNER, home_name},
    service::Ask,
};
use crate::{
    governance::{
        audit::{model::Who, service::Uow},
        catalogs::{
            model::{Draft, Kind, Securable},
            service as catalogs,
        },
        iam::service as iam,
    },
    kernel::{
        auth::Kind as Who_,
        authz::{Privilege, Target},
        error::{Error, Result},
        state::App,
    },
};

/// What a person has to work with in a workspace.
pub struct Places {
    pub catalog: Securable,
    pub schema: Securable,
    pub shared: Securable,
    pub home: Securable,
}

async fn existing(app: &App, ask: &Ask<'_>, path: &[&str]) -> Result<Option<(Securable, Target)>> {
    let names: Vec<String> = path.iter().map(|n| (*n).to_owned()).collect();
    match catalogs::resolve(app, ask.workspace, ask.org, &names).await {
        Ok(found) => Ok(Some(found)),
        Err(Error::NotFound(_)) => Ok(None),
        Err(other) => Err(other),
    }
}

async fn make(
    app: &App,
    ask: &Ask<'_>,
    path: &[&str],
    kind: Kind,
    parent_id: &str,
    owner: &str,
) -> Result<Securable> {
    if let Some((found, _)) = existing(app, ask, path).await? {
        return Ok(found);
    }
    let draft = Draft {
        kind,
        parent_id: parent_id.to_owned(),
        name: (*path.last().unwrap_or(&"")).to_owned(),
        classification: String::new(),
        placement: String::new(),
        consistency: String::new(),
        location: None,
        table: None,
    };
    match catalogs::create_system(app, ask.identity, ask.workspace, ask.org, owner, draft).await {
        Ok(made) => Ok(made),
        // Someone else made it a moment ago: that is as good.
        Err(Error::Conflict(_)) => existing(app, ask, path)
            .await?
            .map(|(found, _)| found)
            .ok_or_else(|| Error::Internal("the reserved place went missing".into())),
        Err(other) => Err(other),
    }
}

/// Makes what is missing and gives the caller what they need to reach it. Only people have a place; anything else is told there is none.
///
/// # Errors
/// Not a person, or the database could not be written.
#[allow(clippy::too_many_lines)]
pub async fn ensure(app: &App, ask: &Ask<'_>) -> Result<Places> {
    if ask.identity.kind != Who_::Person {
        return Err(Error::NotFound("not found".into()));
    }
    let me = format!("user:{}", ask.identity.subject);
    let home_name = home_name(&ask.identity.subject);
    let catalog = make(
        app,
        ask,
        &[catalogs::RESERVED],
        Kind::Catalog,
        "",
        SYSTEM_OWNER,
    )
    .await?;
    let schema = make(
        app,
        ask,
        &[catalogs::RESERVED, FILES],
        Kind::Schema,
        &catalog.id,
        SYSTEM_OWNER,
    )
    .await?;
    let shared = make(
        app,
        ask,
        &[catalogs::RESERVED, FILES, SHARED],
        Kind::Volume,
        &schema.id,
        SYSTEM_OWNER,
    )
    .await?;
    let home = make(
        app,
        ask,
        &[catalogs::RESERVED, FILES, &home_name],
        Kind::Volume,
        &schema.id,
        &me,
    )
    .await?;
    // What a member needs to reach them. Asked quietly: an account admin reaches everything already, and so does a member who was given
    // this before.
    let (_, shared_target) = catalogs::target_in(app, ask.workspace, ask.org, &shared.id).await?;
    if !iam::may(
        app,
        ask.identity,
        ask.org,
        ask.sides,
        Privilege::ReadVolume,
        &shared_target,
    )
    .await?
    {
        let by = &ask.identity.subject;
        let mut uow = Uow::begin(app).await?;
        iam::grant_privileges(
            &mut uow,
            ask.org,
            &me,
            &catalog.id,
            &[Privilege::UseCatalog],
            by,
        )
        .await?;
        iam::grant_privileges(
            &mut uow,
            ask.org,
            &me,
            &schema.id,
            &[Privilege::UseSchema],
            by,
        )
        .await?;
        iam::grant_privileges(
            &mut uow,
            ask.org,
            &me,
            &shared.id,
            &[
                Privilege::Browse,
                Privilege::ReadVolume,
                Privilege::WriteVolume,
            ],
            by,
        )
        .await?;
        uow.audit(
            ask.org,
            &Who::of(ask.identity),
            "workspace.files",
            &format!("workspace {} <- {me}", ask.workspace),
            "ok",
        )
        .await?;
        uow.commit().await?;
    }
    Ok(Places {
        catalog,
        schema,
        shared,
        home,
    })
}

/// The volume behind a name in a `WebDAV` address, as the caller may see it: `shared`, `home`, or `catalog.schema.volume`. The two
/// aliases make the caller's places first if they are not there yet.
///
/// # Errors
/// Not there for this caller.
pub async fn volume_of(
    app: &App,
    ask: &Ask<'_>,
    which: &super::model::Volume,
) -> Result<Securable> {
    use super::model::Volume;
    let path: Vec<String> = match which {
        Volume::Named(names) => names.to_vec(),
        Volume::Shared | Volume::Home => {
            // The common case, one lookup and one check: the place is there and the caller already reaches it.
            let home = home_name(&ask.identity.subject);
            let path: [&str; 3] = [
                catalogs::RESERVED,
                FILES,
                if matches!(which, Volume::Shared) {
                    SHARED
                } else {
                    &home
                },
            ];
            if let Some((entry, target)) = existing(app, ask, &path).await?
                && iam::may(
                    app,
                    ask.identity,
                    ask.org,
                    ask.sides,
                    Privilege::ReadVolume,
                    &target,
                )
                .await?
            {
                return Ok(entry);
            }
            let places = ensure(app, ask).await?;
            return Ok(if matches!(which, Volume::Shared) {
                places.shared
            } else {
                places.home
            });
        }
    };
    let (entry, _) = catalogs::resolve(app, ask.workspace, ask.org, &path).await?;
    if entry.kind != Kind::Volume {
        return Err(Error::NotFound("not found".into()));
    }
    Ok(entry)
}
