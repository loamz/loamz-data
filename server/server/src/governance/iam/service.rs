//! Grants, and the one place a request asks "may I?". Everything else calls [`require`] or [`allowed`].

use super::{model, store};
use crate::{
    governance::audit::{model::Who, service as audit, service::Uow},
    kernel::{
        auth::Identity,
        authz::{Grant, Privilege, Role, Side, Target, authorize, can_see},
        error::{Denied, Error, Result},
        now_ms,
        state::App,
    },
};

/// What the caller's identities hold in the organization.
///
/// # Errors
/// The database could not be read.
pub async fn grants_of(app: &App, org: &str, sides: &[Side]) -> Result<Vec<Grant>> {
    let mut conn = app.db.pool().acquire().await?;
    let mut out = Vec::new();
    for side in sides {
        out.extend(store::held_by(&mut conn, org, &side.principals).await?);
    }
    Ok(out)
}

/// A job's own token narrows the person it runs for: it may read only what it declared to read and write only what it declared to
/// write, and may do nothing else (create, manage, drop). A request without such a token is not narrowed.
#[must_use]
pub fn within_scope(identity: &Identity, need: Privilege, target: &Target) -> bool {
    let Some(scope) = &identity.scope else {
        return true;
    };
    let list = match need {
        Privilege::Select | Privilege::ReadVolume => &scope.reads,
        Privilege::Modify | Privilege::WriteVolume => &scope.writes,
        // A run that declared a table to write may look at the catalog and schema above it, and create a table in a schema it named.
        Privilege::UseCatalog | Privilege::UseSchema | Privilege::Browse => {
            return scope.may_see(target.id());
        }
        Privilege::CreateTable => return scope.may_create_in(target.id()),
        Privilege::UseConnection => return scope.may_use_connection(target.id()),
        _ => return false,
    };
    list.iter().any(|id| id == target.id())
}

/// The same decision as [`require`], from grants already loaded (for filtering a list).
#[must_use]
pub fn allowed(sides: &[Side], grants: &[Grant], need: Privilege, target: &Target) -> bool {
    authorize(sides, need, target, grants)
}

#[must_use]
pub fn visible(sides: &[Side], grants: &[Grant], target: &Target) -> bool {
    can_see(sides, target, grants)
}

/// Whether the caller may do this, asked quietly: nothing is recorded (used to decide how much to hand out, not to refuse).
///
/// # Errors
/// The database could not be read.
pub async fn may(
    app: &App,
    identity: &Identity,
    org: &str,
    sides: &[Side],
    need: Privilege,
    target: &Target,
) -> Result<bool> {
    let grants = grants_of(app, org, sides).await?;
    Ok(within_scope(identity, need, target) && allowed(sides, &grants, need, target))
}

/// Allows the call or ends it. A caller who may not even see the thing is told it does not exist, so a refusal never reveals
/// what is there. Every refusal is recorded.
///
/// # Errors
/// `NotFound` if the caller may not see the target, `Denied` if it may see it but not do this.
pub async fn require(
    app: &App,
    identity: &Identity,
    org: &str,
    sides: &[Side],
    need: Privilege,
    target: &Target,
) -> Result<()> {
    let grants = grants_of(app, org, sides).await?;
    if within_scope(identity, need, target) && allowed(sides, &grants, need, target) {
        return Ok(());
    }
    audit::record(
        app,
        org,
        &Who::of(identity),
        need.as_str(),
        &target.label,
        "denied",
    )
    .await?;
    // A running job knows only what it declared: anything else is not there for it, whatever the person behind it may see.
    let known = within_scope(identity, need, target);
    if known && visible(sides, &grants, target) {
        Err(Error::Denied(Denied {
            action: need.as_str(),
            target: target.label.clone(),
        }))
    } else {
        Err(Error::NotFound("not found".into()))
    }
}

/// A person's code editor works with data as the person, but who may do what is for the person to change from their own browser.
fn refuse_editor(identity: &Identity, target: &Target) -> Result<()> {
    if identity.is_editor() {
        return Err(Error::Denied(Denied {
            action: "change access",
            target: target.label.clone(),
        }));
    }
    Ok(())
}

/// Gives a principal a role on a target. Needs `MANAGE`.
///
/// # Errors
/// Not allowed, or a malformed principal.
pub async fn assign(
    app: &App,
    identity: &Identity,
    org: &str,
    sides: &[Side],
    target: &Target,
    principal: &str,
    role: Role,
) -> Result<()> {
    refuse_editor(identity, target)?;
    require(app, identity, org, sides, Privilege::Manage, target).await?;
    if target.is_read_only_system() && role != Role::Reader {
        return Err(Error::Invalid(
            "system tables can only be shared with the reader role".into(),
        ));
    }
    if !crate::governance::orgs::model::valid_principal(principal) {
        return Err(Error::Invalid("principal is not valid".into()));
    }
    let now = now_ms();
    let mut uow = Uow::begin(app).await?;
    if crate::governance::orgs::service::is_erasing_in(&mut uow.tx, org, principal).await? {
        return Err(Error::NotFound("not found".into()));
    }
    for (securable, privilege) in model::placement(target, role) {
        store::put(
            &mut *uow.tx,
            org,
            principal,
            &securable,
            privilege.as_str(),
            &identity.subject,
            now,
        )
        .await?;
    }
    uow.audit(
        org,
        &Who::of(identity),
        &format!("grant.{}", role.as_str()),
        &format!("{} <- {principal}", target.label),
        "ok",
    )
    .await?;
    uow.commit().await
}

/// Takes every privilege a principal holds directly on a target. Needs `MANAGE`.
///
/// # Errors
/// Not allowed, or the principal held nothing there.
pub async fn revoke(
    app: &App,
    identity: &Identity,
    org: &str,
    sides: &[Side],
    target: &Target,
    principal: &str,
) -> Result<()> {
    refuse_editor(identity, target)?;
    require(app, identity, org, sides, Privilege::Manage, target).await?;
    let mut uow = Uow::begin(app).await?;
    if store::remove(&mut *uow.tx, org, principal, target.id()).await? == 0 {
        return Err(Error::NotFound("that principal holds nothing here".into()));
    }
    uow.audit(
        org,
        &Who::of(identity),
        "revoke",
        &format!("{} <- {principal}", target.label),
        "ok",
    )
    .await?;
    uow.commit().await
}

/// Who holds what directly on a target, as `(principal, privileges)`. Needs `MANAGE`.
///
/// # Errors
/// Not allowed.
pub async fn list(
    app: &App,
    identity: &Identity,
    org: &str,
    sides: &[Side],
    target: &Target,
) -> Result<Vec<(String, Vec<String>)>> {
    require(app, identity, org, sides, Privilege::Manage, target).await?;
    let mut by: Vec<(String, Vec<String>)> = Vec::new();
    for (principal, privilege) in store::on(app.db.pool(), org, target.id()).await? {
        match by.last_mut() {
            Some((p, list)) if *p == principal => list.push(privilege),
            _ => by.push((principal, vec![privilege])),
        }
    }
    Ok(by)
}

/// Gives a principal exactly these privileges on a securable, inside the caller's unit of work. Loamz's own doing, for what it keeps
/// itself (the reserved catalog): nothing here is a person's choice, so no `MANAGE` is asked.
///
/// # Errors
/// The database could not be written.
pub async fn grant_privileges(
    uow: &mut Uow<'_>,
    org: &str,
    principal: &str,
    securable: &str,
    privileges: &[Privilege],
    by: &str,
) -> Result<()> {
    for privilege in privileges {
        store::put(
            &mut *uow.tx,
            org,
            principal,
            securable,
            privilege.as_str(),
            by,
            now_ms(),
        )
        .await?;
    }
    Ok(())
}

/// Gives the agent that made something the right to keep working with it (the person who asked owns it).
///
/// # Errors
/// The database could not be written.
pub async fn grant_all(
    uow: &mut Uow<'_>,
    org: &str,
    principal: &str,
    securable: &str,
    by: &str,
) -> Result<()> {
    store::put(
        &mut *uow.tx,
        org,
        principal,
        securable,
        Privilege::AllPrivileges.as_str(),
        by,
        now_ms(),
    )
    .await
}

/// Used by lifecycle when a securable is dropped.
///
/// # Errors
/// The database could not be written.
pub async fn forget_securable(uow: &mut Uow<'_>, org: &str, securable: &str) -> Result<()> {
    store::remove_on(&mut *uow.tx, org, securable).await
}

/// Used by lifecycle when a person is erased.
///
/// # Errors
/// The database could not be written.
pub async fn forget_principal(uow: &mut Uow<'_>, org: &str, principal: &str) -> Result<()> {
    store::remove_for(&mut *uow.tx, org, principal).await
}

/// How many grants a principal still holds (the erase check).
///
/// # Errors
/// The database could not be read.
pub async fn count_for(app: &App, org: &str, principal: &str) -> Result<i64> {
    store::count_for(app.db.pool(), org, principal).await
}
