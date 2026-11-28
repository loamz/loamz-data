//! Workspaces and who works in them. Account admins manage workspaces; a workspace's admins manage who is assigned and what
//! they are entitled to. An account admin is an implicit admin of every workspace of their organization, so nobody can lock
//! the account out of its own workspaces.

use super::{
    model::{Member, Role, Workspace, best_role, valid_name},
    store,
};
use crate::{
    governance::{
        audit::{model::Who, service::Uow},
        orgs::{model::belongs, service as orgs},
    },
    kernel::{
        auth::Identity,
        authz::Side,
        error::{Denied, Error, Result},
        new_id, now_ms,
        state::App,
    },
};

/// What the caller is in a workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Account admin: may do everything here, and need not be assigned.
    Account,
    Member(Role),
}

impl Standing {
    #[must_use]
    pub fn is_admin(self) -> bool {
        matches!(self, Self::Account | Self::Member(Role::Admin))
    }

    /// The role this standing has the places of (an account admin has all).
    #[must_use]
    pub fn role(self) -> Role {
        match self {
            Self::Account => Role::Admin,
            Self::Member(r) => r,
        }
    }
}

/// The workspace and the caller's standing in it. A workspace the caller is not part of is "not found".
///
/// # Errors
/// `NotFound`.
pub async fn open(app: &App, identity: &Identity, id: &str) -> Result<(Workspace, Standing)> {
    let gone = || Error::NotFound("not found".into());
    let w = store::get(app.db.pool(), id).await?.ok_or_else(gone)?;
    if !belongs(identity, &w.org_id) {
        return Err(gone());
    }
    orgs::require_active(app, &w.org_id).await?;
    // A service principal belongs to one workspace and can open no other.
    if identity
        .confined_to
        .as_deref()
        .is_some_and(|only| only != id)
    {
        return Err(gone());
    }
    let sides = orgs::sides(app, identity, &w.org_id).await?;
    // Every side must stand somewhere in the workspace: an agent is let in only if it was assigned too.
    let members = store::members(app.db.pool(), id).await?;
    let mut standing = Standing::Account;
    let mut worst: Option<Standing> = None;
    for side in &sides {
        let s = if side.account_admin {
            Some(Standing::Account)
        } else {
            best_role(&members, &side.principals).map(Standing::Member)
        };
        match s {
            None => return Err(gone()),
            Some(s) => worst = Some(worst.map_or(s, |w| if rank(s) < rank(w) { s } else { w })),
        }
    }
    if let Some(w) = worst {
        standing = w;
    }
    Ok((w, standing))
}

fn rank(s: Standing) -> u8 {
    match s {
        Standing::Member(r) => r.rank(),
        Standing::Account => Role::Admin.rank() + 1,
    }
}

pub async fn deny(app: &App, identity: &Identity, w: &Workspace, action: &'static str) -> Error {
    let _ = crate::governance::audit::service::record(
        app,
        &w.org_id,
        &Who::of(identity),
        action,
        &format!("workspace {}", w.id),
        "denied",
    )
    .await;
    Error::Denied(Denied {
        action,
        target: format!("workspace {}", w.name),
    })
}

/// The workspaces of an organization the caller may open.
///
/// # Errors
/// Not part of the organization.
pub async fn mine(app: &App, identity: &Identity, org: &str) -> Result<Vec<(Workspace, Standing)>> {
    orgs::get(app, identity, org).await?;
    let mut out = Vec::new();
    for w in store::in_org(app.db.pool(), org).await? {
        if let Ok((w, s)) = open(app, identity, &w.id).await {
            out.push((w, s));
        }
    }
    Ok(out)
}

/// Creates a workspace. Account admins only. The creator is its first admin.
///
/// # Errors
/// Not an account admin, a bad or taken name.
pub async fn create(app: &App, identity: &Identity, org: &str, name: &str) -> Result<Workspace> {
    orgs::require_admin(app, identity, org).await?;
    if !valid_name(name) {
        return Err(Error::Invalid(
            "a workspace name is words, digits, spaces and dashes, up to 64 characters".into(),
        ));
    }
    let w = Workspace {
        id: new_id(),
        org_id: org.to_owned(),
        name: name.to_owned(),
        created_ms: now_ms(),
    };
    let mut uow = Uow::begin(app).await?;
    orgs::check_resource_cap(&mut uow.tx, org, "workspaces").await?;
    if store::name_taken(&mut *uow.tx, org, name).await? {
        return Err(Error::Conflict(format!(
            "there is already a workspace called {name}"
        )));
    }
    store::insert(&mut *uow.tx, &w, &identity.subject).await?;
    store::provision_system(&mut uow.tx, &w).await?;
    store::put_member(
        &mut *uow.tx,
        &w.id,
        &format!("user:{}", identity.subject),
        Role::Admin,
        w.created_ms,
    )
    .await?;
    uow.audit(
        org,
        &Who::of(identity),
        "workspace.create",
        &format!("workspace {}", w.id),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(w)
}

/// # Errors
/// Not an account admin, a bad or taken name.
pub async fn rename(app: &App, identity: &Identity, id: &str, name: &str) -> Result<Workspace> {
    let (w, standing) = open(app, identity, id).await?;
    if standing != Standing::Account {
        return Err(deny(app, identity, &w, "rename a workspace").await);
    }
    if !valid_name(name) {
        return Err(Error::Invalid(
            "a workspace name is words, digits, spaces and dashes, up to 64 characters".into(),
        ));
    }
    let mut uow = Uow::begin(app).await?;
    if store::name_taken(&mut *uow.tx, &w.org_id, name).await? {
        return Err(Error::Conflict(format!(
            "there is already a workspace called {name}"
        )));
    }
    store::rename(&mut *uow.tx, id, name).await?;
    uow.audit(
        &w.org_id,
        &Who::of(identity),
        "workspace.rename",
        &format!("workspace {id}"),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(Workspace {
        name: name.to_owned(),
        ..w
    })
}

/// Whether the workspace still exists inside the caller's write transaction.
pub(crate) async fn exists_in(c: &mut sqlx::AnyConnection, id: &str) -> Result<bool> {
    Ok(store::get(c, id).await?.is_some())
}

/// Removes a workspace and its assignments after its owned resources are removed.
///
/// # Errors
/// Not an account admin, or the workspace still owns resources.
pub async fn delete(app: &App, identity: &Identity, id: &str, catalogs: i64) -> Result<()> {
    let (w, standing) = open(app, identity, id).await?;
    if standing != Standing::Account {
        return Err(deny(app, identity, &w, "delete a workspace").await);
    }
    if catalogs > 0 {
        return Err(Error::Conflict(
            "this workspace still owns catalogs or compute: remove them first".into(),
        ));
    }
    let mut uow = Uow::begin(app).await?;
    if store::has_storage(&mut uow.tx, id).await? {
        return Err(Error::Conflict(
            "this workspace still has storage credentials or locations: remove them first".into(),
        ));
    }
    store::delete(&mut uow.tx, id).await?;
    uow.audit(
        &w.org_id,
        &Who::of(identity),
        "workspace.delete",
        &format!("workspace {id}"),
        "ok",
    )
    .await?;
    uow.commit().await
}

/// # Errors
/// Not an admin of the workspace.
pub async fn members(app: &App, identity: &Identity, id: &str) -> Result<Vec<Member>> {
    let (w, standing) = open(app, identity, id).await?;
    if !standing.is_admin() {
        return Err(deny(app, identity, &w, "list workspace members").await);
    }
    store::members(app.db.pool(), id).await
}

/// For each side of a request (the person, and the agent acting for them), whether it is an admin of the workspace: an account admin, or
/// assigned as its admin. The caller has already opened the workspace.
///
/// # Errors
/// The database could not be read.
pub async fn admin_sides(app: &App, id: &str, sides: &[Side]) -> Result<Vec<bool>> {
    let members = store::members(app.db.pool(), id).await?;
    Ok(sides
        .iter()
        .map(|s| s.account_admin || best_role(&members, &s.principals) == Some(Role::Admin))
        .collect())
}

/// The people (not groups or service principals) assigned to a workspace, with their role: for what must name them all to another tool. The
/// caller has already opened the workspace.
///
/// # Errors
/// The database could not be read.
pub async fn user_members(app: &App, id: &str) -> Result<Vec<(String, Role)>> {
    Ok(store::members(app.db.pool(), id)
        .await?
        .into_iter()
        .filter(|m| m.principal.starts_with("user:"))
        .map(|m| (m.principal, m.role))
        .collect())
}

/// A person or service as it is shown: a name to read, and an email for a person.
pub struct Shown {
    pub principal: String,
    pub name: String,
    pub email: Option<String>,
}

const PROFILE_LIFE: std::time::Duration = std::time::Duration::from_mins(5);

async fn profile_of(app: &App, subject: &str) -> Option<crate::kernel::directory::Profile> {
    {
        let held = app.profiles.lock().ok()?;
        if let Some((at, got)) = held.get(subject)
            && at.elapsed() < PROFILE_LIFE
        {
            return got.clone();
        }
    }
    let got = match app.directory.as_ref()?.profile(subject).await {
        Ok(got) => got,
        Err(e) => {
            tracing::warn!(error = %e, "the directory could not say who a person is");
            return None;
        }
    };
    if let Ok(mut held) = app.profiles.lock() {
        if held.len() > 5000 {
            held.clear();
        }
        held.insert(subject.to_owned(), (std::time::Instant::now(), got.clone()));
    }
    got
}

/// How to show the people and services of this workspace, so a screen can say "Ana" and not an id. Anyone in the workspace may ask, but only
/// its own members, its service principals and the asker are answered: this is not a way to search an organization.
///
/// # Errors
/// Not part of the workspace.
pub async fn people(
    app: &App,
    identity: &Identity,
    id: &str,
    wanted: &[String],
) -> Result<Vec<Shown>> {
    open(app, identity, id).await?;
    let members = store::members(app.db.pool(), id).await?;
    let services = store::service_principals(app.db.pool(), id).await?;
    let me = format!("user:{}", identity.subject);
    let mut shown = Vec::new();
    for principal in wanted.iter().take(100) {
        if let Some(subject) = principal.strip_prefix("user:") {
            if *principal != me && !members.iter().any(|m| m.principal == *principal) {
                continue;
            }
            if let Some(p) = profile_of(app, subject).await {
                shown.push(Shown {
                    principal: principal.clone(),
                    name: p.name,
                    email: Some(p.email).filter(|e| !e.is_empty()),
                });
            }
        } else if let Some(sp) = principal.strip_prefix("sp:")
            && let Some(found) = services.iter().find(|s| s.id == sp)
        {
            shown.push(Shown {
                principal: principal.clone(),
                name: found.name.clone(),
                email: None,
            });
        }
    }
    Ok(shown)
}

/// Assigns a person, group or service principal to the workspace, or changes their role.
///
/// # Errors
/// Not an admin of the workspace, or the principal is not valid.
pub async fn assign(
    app: &App,
    identity: &Identity,
    id: &str,
    principal: &str,
    role: Role,
) -> Result<()> {
    let (w, standing) = open(app, identity, id).await?;
    if !standing.is_admin() || identity.is_editor() {
        return Err(deny(app, identity, &w, "assign to a workspace").await);
    }
    if !crate::governance::orgs::model::valid_principal(principal) {
        return Err(Error::Invalid("principal is not valid".into()));
    }
    let mut uow = Uow::begin(app).await?;
    if orgs::is_erasing_in(&mut uow.tx, &w.org_id, principal).await? {
        return Err(Error::NotFound("not found".into()));
    }
    store::put_member(&mut *uow.tx, id, principal, role, now_ms()).await?;
    uow.audit(
        &w.org_id,
        &Who::of(identity),
        &format!("workspace.assign.{}", role.as_str()),
        &format!("workspace {id} <- {principal}"),
        "ok",
    )
    .await?;
    uow.commit().await
}

/// Takes a principal out of the workspace. A workspace always keeps one admin.
///
/// # Errors
/// Not an admin, not assigned, or the last admin.
pub async fn unassign(app: &App, identity: &Identity, id: &str, principal: &str) -> Result<()> {
    let (w, standing) = open(app, identity, id).await?;
    if !standing.is_admin() || identity.is_editor() {
        return Err(deny(app, identity, &w, "unassign from a workspace").await);
    }
    let mut uow = Uow::begin(app).await?;
    let all = store::members(&mut *uow.tx, id).await?;
    let admins = all.iter().filter(|m| m.role == Role::Admin).count();
    if all
        .iter()
        .any(|m| m.principal == principal && m.role == Role::Admin)
        && admins <= 1
    {
        return Err(Error::Conflict(
            "a workspace needs at least one admin".into(),
        ));
    }
    if store::remove_member(&mut uow.tx, id, principal).await? == 0 {
        return Err(Error::NotFound(
            "that principal is not assigned here".into(),
        ));
    }
    uow.audit(
        &w.org_id,
        &Who::of(identity),
        "workspace.unassign",
        &format!("workspace {id} <- {principal}"),
        "ok",
    )
    .await?;
    // Their editor session and its token go with the assignment, in the same transaction.
    let had_editor =
        super::editor::end_in(&mut uow, &w.org_id, &Who::of(identity), id, principal).await?;
    uow.commit().await?;
    if had_editor && let Some(person) = principal.strip_prefix("user:") {
        super::editor::stop_host(app, person, id).await;
    }
    Ok(())
}

/// What each assigned principal is entitled to, as `(principal, entitlement)`.
///
/// # Errors
/// Not an admin of the workspace.
pub async fn entitlements(
    app: &App,
    identity: &Identity,
    id: &str,
) -> Result<Vec<(String, String)>> {
    let (w, standing) = open(app, identity, id).await?;
    if !standing.is_admin() {
        return Err(deny(app, identity, &w, "list entitlements").await);
    }
    store::entitlements(app.db.pool(), id).await
}

/// Gives or takes an entitlement. The principal must be assigned to the workspace.
///
/// # Errors
/// Not an admin, an unknown entitlement, or the principal is not assigned.
pub async fn set_entitlement(
    app: &App,
    identity: &Identity,
    id: &str,
    principal: &str,
    entitlement: &str,
    on: bool,
) -> Result<()> {
    let (w, standing) = open(app, identity, id).await?;
    if !standing.is_admin() || identity.is_editor() {
        return Err(deny(app, identity, &w, "change entitlements").await);
    }
    if !super::model::ENTITLEMENTS.contains(&entitlement) {
        return Err(Error::Invalid(format!(
            "entitlement must be one of {}",
            super::model::ENTITLEMENTS.join(", ")
        )));
    }
    let mut uow = Uow::begin(app).await?;
    if orgs::is_erasing_in(&mut uow.tx, &w.org_id, principal).await? {
        return Err(Error::NotFound("not found".into()));
    }
    if !store::members(&mut *uow.tx, id)
        .await?
        .iter()
        .any(|m| m.principal == principal)
    {
        return Err(Error::Invalid(
            "assign the principal to the workspace first".into(),
        ));
    }
    if on {
        store::put_entitlement(&mut *uow.tx, id, principal, entitlement).await?;
    } else {
        store::remove_entitlement(&mut *uow.tx, id, principal, entitlement).await?;
    }
    uow.audit(
        &w.org_id,
        &Who::of(identity),
        if on {
            "workspace.entitle"
        } else {
            "workspace.unentitle"
        },
        &format!("workspace {id} <- {principal} {entitlement}"),
        "ok",
    )
    .await?;
    uow.commit().await
}

/// Whether the caller holds the entitlement in the workspace (through themselves or a group). Account admins and workspace
/// admins hold them all.
///
/// # Errors
/// The database could not be read.
pub async fn entitled(
    app: &App,
    identity: &Identity,
    id: &str,
    standing: Standing,
    entitlement: &str,
) -> Result<bool> {
    // An agent acting for a person is entitled only where both are: the person's entitlement is not the agent's to borrow, and
    // an admin's agent is not an admin. Each side stands on its own.
    let Some(w) = store::get(app.db.pool(), id).await? else {
        return Ok(false);
    };
    let sides = orgs::sides(app, identity, &w.org_id).await?;
    if sides.len() == 1 {
        if standing.is_admin() {
            return Ok(true);
        }
        let held = store::entitlements(app.db.pool(), id).await?;
        return Ok(held
            .iter()
            .any(|(p, e)| e == entitlement && identity.principals().contains(p)));
    }
    let members = store::members(app.db.pool(), id).await?;
    let held = store::entitlements(app.db.pool(), id).await?;
    Ok(sides.iter().all(|side| {
        side.account_admin
            || best_role(&members, &side.principals) == Some(Role::Admin)
            || held
                .iter()
                .any(|(p, e)| e == entitlement && side.principals.contains(p))
    }))
}

/// Used when a person is erased.
///
/// # Errors
/// The database could not be written.
pub async fn forget_principal(uow: &mut Uow<'_>, org: &str, principal: &str) -> Result<()> {
    store::forget_principal(&mut uow.tx, org, principal).await?;
    super::editor::forget_person(uow, principal).await
}

/// How many workspace assignments a principal still has (the erase check).
///
/// # Errors
/// The database could not be read.
pub async fn count_assignments(app: &App, org: &str, principal: &str) -> Result<i64> {
    store::count_assignments(app.db.pool(), org, principal).await
}
