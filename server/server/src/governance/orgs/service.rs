//! Organizations and who manages them. The account of a Keycloak organization is created by someone who holds the
//! Keycloak role `account-admin` and belongs to it; a person's own space exists for them from the first sign-in.

use super::{
    model::{
        Entitlements, Invited, Org, belongs, personal_id, valid_alias, valid_email, valid_name,
        valid_principal,
    },
    store,
};
use crate::{
    governance::audit::{model::Who, service::Uow},
    kernel::{
        auth::{ACCOUNT_ADMIN_ROLE, Identity, PLATFORM_ADMIN_ROLE},
        authz::Side,
        directory::{Directory, NewPerson},
        error::{Error, Result},
        now_ms,
        state::App,
    },
};

/// The organization, if the caller belongs to it. Anything else is "not found": nobody learns which accounts exist.
///
/// # Errors
/// `NotFound`.
pub async fn get(app: &App, identity: &Identity, org: &str) -> Result<Org> {
    if !belongs(identity, org) {
        return Err(Error::NotFound("not found".into()));
    }
    store::get(app.db.pool(), org)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))
}

/// Makes sure the person's own space exists, and returns it. Cheap when it does.
///
/// # Errors
/// The database could not be written.
pub async fn ensure_personal(app: &App, identity: &Identity) -> Result<Org> {
    let id = personal_id(&identity.subject);
    if let Some(o) = store::get(app.db.pool(), &id).await? {
        return Ok(o);
    }
    let o = Org {
        id: id.clone(),
        kind: "personal".into(),
        alias: "Personal".into(),
        created_ms: now_ms(),
        suspended: false,
    };
    let mut uow = Uow::begin(app).await?;
    // Another request may have made it while we waited for our turn.
    if let Some(existing) = store::get(&mut *uow.tx, &id).await? {
        return Ok(existing);
    }
    let me = format!("user:{}", identity.subject);
    store::insert(&mut *uow.tx, &o, &identity.subject).await?;
    store::add_admin(&mut *uow.tx, &id, &me, &identity.subject, o.created_ms).await?;
    uow.audit(
        &id,
        &Who::of(identity),
        "account.create",
        &format!("org {id}"),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(o)
}

/// Creates the Data account of a Keycloak organization the caller belongs to. Needs the Keycloak role `account-admin`; the
/// creator becomes its first admin.
///
/// # Errors
/// Not allowed, not a member, or the account exists.
pub async fn create(app: &App, identity: &Identity, org: &str) -> Result<Org> {
    let reference = identity
        .orgs
        .iter()
        .find(|o| o.id == org)
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    if identity.actor.is_some() || !identity.has_role(ACCOUNT_ADMIN_ROLE) {
        return Err(Error::Denied(crate::kernel::error::Denied {
            action: "create account",
            target: format!("org {org}"),
        }));
    }
    let o = Org {
        id: org.to_owned(),
        kind: "org".into(),
        alias: reference.alias.clone(),
        created_ms: now_ms(),
        suspended: false,
    };
    let mut uow = Uow::begin(app).await?;
    if store::get(&mut *uow.tx, org).await?.is_some() {
        return Err(Error::Conflict(
            "this organization already has an account".into(),
        ));
    }
    store::insert(&mut *uow.tx, &o, &identity.subject).await?;
    store::add_admin(
        &mut *uow.tx,
        org,
        &format!("user:{}", identity.subject),
        &identity.subject,
        o.created_ms,
    )
    .await?;
    uow.audit(
        org,
        &Who::of(identity),
        "account.create",
        &format!("org {org}"),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(o)
}

fn directory(app: &App) -> Result<&dyn Directory> {
    app.directory.as_deref().ok_or_else(|| {
        Error::Unavailable(
            "the directory of people is not connected to this server (LOAMZ_DATA_DIRECTORY_SECRET_FILE)".into(),
        )
    })
}

/// A password for someone's first sign-in, which they must change at once.
fn temporary_password() -> String {
    crate::kernel::new_id().replace('-', "")
}

fn person(email: &str, name: &str) -> Result<NewPerson> {
    if !valid_email(email) {
        return Err(Error::Invalid("the email is not valid".into()));
    }
    if !valid_name(name) {
        return Err(Error::Invalid("the name is not valid".into()));
    }
    Ok(NewPerson {
        email: email.trim().to_lowercase(),
        name: name.trim().to_owned(),
    })
}

/// Makes the person if they are new and adds them to the organization; the answer says what they need to sign in.
async fn invite(app: &App, alias: &str, who: &NewPerson) -> Result<Invited> {
    let password = temporary_password();
    let found = directory(app)?.ensure_person(who, &password).await?;
    directory(app)?.add_member(alias, &found.subject).await?;
    Ok(Invited {
        subject: found.subject,
        email: who.email.clone(),
        temporary_password: found.created.then_some(password),
    })
}

/// Makes a new organization, with its first admin: the installation's admin does this. The organization and its first admin are
/// made in the directory, then the Data account (with its audit entry) in one transaction. Asking again for the same one is safe.
///
/// # Errors
/// The caller is not the platform admin, the alias or the person is not valid, the account exists, or the directory is not
/// connected.
pub async fn create_org(
    app: &App,
    identity: &Identity,
    alias: &str,
    admin_email: &str,
    admin_name: &str,
) -> Result<(Org, Invited)> {
    if identity.actor.is_some() || !identity.has_role(PLATFORM_ADMIN_ROLE) {
        return Err(Error::Denied(crate::kernel::error::Denied {
            action: "create an organization",
            target: format!("org {alias}"),
        }));
    }
    if !valid_alias(alias) {
        return Err(Error::Invalid(
            "the alias is 2 to 40 lower-case letters, digits or dashes".into(),
        ));
    }
    let first = person(admin_email, admin_name)?;
    if store::get(app.db.pool(), alias).await?.is_some() {
        return Err(Error::Conflict("this organization already exists".into()));
    }
    directory(app)?.create_organization(alias).await?;
    let invited = invite(app, alias, &first).await?;
    let o = Org {
        id: alias.to_owned(),
        kind: "org".into(),
        alias: alias.to_owned(),
        created_ms: now_ms(),
        suspended: false,
    };
    let mut uow = Uow::begin(app).await?;
    if store::get(&mut *uow.tx, alias).await?.is_some() {
        return Err(Error::Conflict("this organization already exists".into()));
    }
    store::insert(&mut *uow.tx, &o, &identity.subject).await?;
    store::add_admin(
        &mut *uow.tx,
        alias,
        &format!("user:{}", invited.subject),
        &identity.subject,
        o.created_ms,
    )
    .await?;
    uow.audit(
        alias,
        &Who::of(identity),
        "account.create",
        &format!("org {alias}"),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok((o, invited))
}

/// Adds a person to an organization: an account admin does this. A person who already exists is only added.
///
/// # Errors
/// Not an admin, the person is not valid, or the directory is not connected.
pub async fn add_person(
    app: &App,
    identity: &Identity,
    org: &str,
    email: &str,
    name: &str,
) -> Result<Invited> {
    require_admin(app, identity, org).await?;
    let who = person(email, name)?;
    let o = get(app, identity, org).await?;
    if o.kind != "org" {
        return Err(Error::Invalid("a personal space has no one to add".into()));
    }
    let invited = invite(app, &o.alias, &who).await?;
    let mut uow = Uow::begin(app).await?;
    uow.audit(
        org,
        &Who::of(identity),
        "account.person.add",
        &format!("user:{}", invited.subject),
        "ok",
    )
    .await?;
    uow.commit().await?;
    Ok(invited)
}

/// Whether any of the principals is an account admin of the organization.
///
/// # Errors
/// The database could not be read.
pub async fn is_admin(app: &App, org: &str, principals: &[String]) -> Result<bool> {
    Ok(store::admins(app.db.pool(), org)
        .await?
        .iter()
        .any(|a| principals.contains(a)))
}

/// The sides of a request in this organization: the person (with their groups), and the agent acting for them if any. An
/// agent never inherits the person's admin rights: it is an admin only if it is named as one itself.
///
/// # Errors
/// The database could not be read.
pub async fn sides(app: &App, identity: &Identity, org: &str) -> Result<Vec<Side>> {
    let mut out = vec![Side::of(
        identity,
        is_admin(app, org, &identity.principals()).await?,
    )];
    if let Some(actor) = identity.actor_principals() {
        let admin = is_admin(app, org, &actor).await?;
        out.push(Side {
            principals: actor,
            account_admin: admin,
            only_catalogs: identity.only_catalogs.clone(),
        });
    }
    Ok(out)
}

/// The admins of the account, as principals.
///
/// # Errors
/// Not an admin.
pub async fn admins(app: &App, identity: &Identity, org: &str) -> Result<Vec<String>> {
    require_admin(app, identity, org).await?;
    store::admins(app.db.pool(), org).await
}

/// # Errors
/// Not an admin.
pub async fn require_admin(app: &App, identity: &Identity, org: &str) -> Result<()> {
    get(app, identity, org).await?;
    // A person's code editor never manages the account, whatever the person may do from their own browser.
    if !identity.is_editor()
        && sides(app, identity, org)
            .await?
            .iter()
            .all(|s| s.account_admin)
    {
        return Ok(());
    }
    let who = Who::of(identity);
    crate::governance::audit::service::record(
        app,
        org,
        &who,
        "manage account",
        &format!("org {org}"),
        "denied",
    )
    .await?;
    Err(Error::Denied(crate::kernel::error::Denied {
        action: "manage the account",
        target: format!("org {org}"),
    }))
}

pub async fn require_active(app: &App, org: &str) -> Result<()> {
    match store::get(app.db.pool(), org).await? {
        None => Err(Error::NotFound("no such organization".into())),
        Some(o) if o.suspended => Err(Error::Unavailable("this organization is suspended".into())),
        Some(_) => Ok(()),
    }
}

/// Suspends or resumes an organization and cancels its work in the same audited transaction.
/// Only the installation's admin reaches a platform route; anyone else is told it is not there, before anything they sent is read.
///
/// # Errors
/// Not the platform admin (not found).
pub fn require_platform_admin(identity: &Identity) -> Result<()> {
    if identity.has_role(PLATFORM_ADMIN_ROLE) {
        Ok(())
    } else {
        Err(Error::NotFound("not found".into()))
    }
}

pub async fn set_suspended(
    app: &App,
    identity: &Identity,
    org: &str,
    suspended: bool,
) -> Result<()> {
    require_platform_admin(identity)?;
    let found = store::get(app.db.pool(), org)
        .await?
        .ok_or_else(|| Error::NotFound("no such organization".into()))?;
    if found.kind != "org" {
        return Err(Error::NotFound("no such organization".into()));
    }
    let mut uow = Uow::begin(app).await?;
    if store::set_suspended(&mut uow.tx, org, suspended, now_ms()).await? {
        uow.audit(
            org,
            &Who::of(identity),
            if suspended {
                "org.suspend"
            } else {
                "org.resume"
            },
            &format!("org {org}"),
            "ok",
        )
        .await?;
    }
    uow.commit().await
}

pub async fn entitlements(app: &App, identity: &Identity, org: &str) -> Result<Entitlements> {
    require_admin(app, identity, org).await?;
    store::entitlements(app.db.pool(), org).await
}

pub async fn set_entitlements(
    app: &App,
    identity: &Identity,
    org: &str,
    limits: Entitlements,
) -> Result<()> {
    require_admin(app, identity, org).await?;
    limits
        .validate()
        .map_err(|why| Error::Invalid(why.into()))?;
    let mut uow = Uow::begin(app).await?;
    store::set_entitlements(&mut uow.tx, org, &limits).await?;
    uow.audit(
        org,
        &Who::of(identity),
        "account.entitlements.set",
        &format!("org {org}"),
        "ok",
    )
    .await?;
    uow.commit().await
}

pub async fn check_resource_cap(
    conn: &mut sqlx::AnyConnection,
    org: &str,
    kind: &str,
) -> Result<()> {
    store::check_resource_cap(conn, org, kind).await
}

pub async fn require_admin_hidden(app: &App, identity: &Identity, org: &str) -> Result<()> {
    match require_admin(app, identity, org).await {
        Err(Error::Denied(_)) => Err(Error::NotFound("not found".into())),
        result => result,
    }
}

pub async fn is_erasing(app: &App, org: &str, principal: &str) -> Result<bool> {
    store::erasing(app.db.pool(), org, principal).await
}

pub async fn is_erasing_in(
    conn: &mut sqlx::AnyConnection,
    org: &str,
    principal: &str,
) -> Result<bool> {
    store::erasing(&mut *conn, org, principal).await
}

/// # Errors
/// Not an admin, or the principal is not valid.
pub async fn add_admin(app: &App, identity: &Identity, org: &str, principal: &str) -> Result<()> {
    require_admin(app, identity, org).await?;
    if !valid_principal(principal) {
        return Err(Error::Invalid("principal is not valid".into()));
    }
    let mut uow = Uow::begin(app).await?;
    if is_erasing_in(&mut uow.tx, org, principal).await? {
        return Err(Error::NotFound("not found".into()));
    }
    store::add_admin(&mut *uow.tx, org, principal, &identity.subject, now_ms()).await?;
    uow.audit(
        org,
        &Who::of(identity),
        "account.admin.add",
        principal,
        "ok",
    )
    .await?;
    uow.commit().await
}

/// An account always keeps at least one admin.
///
/// # Errors
/// Not an admin, not an admin there, or the last one.
pub async fn remove_admin(
    app: &App,
    identity: &Identity,
    org: &str,
    principal: &str,
) -> Result<()> {
    require_admin(app, identity, org).await?;
    let mut uow = Uow::begin(app).await?;
    if store::admins(&mut *uow.tx, org).await?.len() <= 1 {
        return Err(Error::Conflict(
            "an account needs at least one admin".into(),
        ));
    }
    if store::remove_admin(&mut *uow.tx, org, principal).await? == 0 {
        return Err(Error::NotFound("that principal is not an admin".into()));
    }
    uow.audit(
        org,
        &Who::of(identity),
        "account.admin.remove",
        principal,
        "ok",
    )
    .await?;
    uow.commit().await
}

/// Used when a person is erased: they stop being an admin, unless that would leave the account with none.
///
/// # Errors
/// They are the last admin, or the database could not be written.
pub async fn forget_principal(uow: &mut Uow<'_>, org: &str, principal: &str) -> Result<()> {
    let admins = store::admins(&mut *uow.tx, org).await?;
    if admins.iter().any(|a| a == principal) {
        if admins.len() <= 1 {
            return Err(Error::Conflict(
                "they are the account's only admin: add another admin first".into(),
            ));
        }
        store::remove_admin(&mut *uow.tx, org, principal).await?;
    }
    Ok(())
}

/// Whether the principal is still an admin of the account (the erase check).
///
/// # Errors
/// The database could not be read.
pub async fn still_admin(app: &App, org: &str, principal: &str) -> Result<bool> {
    Ok(store::admins(app.db.pool(), org)
        .await?
        .iter()
        .any(|a| a == principal))
}

pub async fn can_forget_principal_in(
    conn: &mut sqlx::AnyConnection,
    org: &str,
    principal: &str,
) -> Result<()> {
    sqlx::query("UPDATE account_admins SET principal = principal WHERE org_id = $1")
        .bind(org)
        .execute(&mut *conn)
        .await?;
    let admins = store::admins(&mut *conn, org).await?;
    if admins.len() == 1 && admins[0] == principal {
        return Err(Error::Conflict(
            "they are the account's only admin: add another admin first".into(),
        ));
    }
    Ok(())
}

/// One organization as the signed-in person sees it.
#[derive(Debug)]
pub struct Membership {
    pub id: String,
    pub alias: String,
    pub kind: String,
    /// Whether Data has an account for it yet.
    pub has_account: bool,
    pub admin: bool,
}

/// The person's own space (made if needed) and every organization named in their token.
///
/// # Errors
/// The database could not be read or written.
pub async fn memberships(app: &App, identity: &Identity) -> Result<Vec<Membership>> {
    let mut out = Vec::new();
    // Only a person has a space of their own; a service (a service principal, a client) works in organizations.
    if identity.kind == crate::kernel::auth::Kind::Person {
        let personal = ensure_personal(app, identity).await?;
        out.push(Membership {
            id: personal.id.clone(),
            alias: personal.alias,
            kind: personal.kind,
            has_account: true,
            admin: is_admin(app, &personal.id, &identity.principals()).await?,
        });
    }
    for r in &identity.orgs {
        let mut org = store::get(app.db.pool(), &r.id).await?;
        // An organization is set up the first time its admin (the Keycloak role `account-admin`) signs in: nobody asks for it.
        if org.is_none() && identity.actor.is_none() && identity.has_role(ACCOUNT_ADMIN_ROLE) {
            org = match create(app, identity, &r.id).await {
                Ok(o) => Some(o),
                // Another request set it up first.
                Err(Error::Conflict(_)) => store::get(app.db.pool(), &r.id).await?,
                Err(e) => return Err(e),
            };
        }
        let admin = if org.is_some() {
            is_admin(app, &r.id, &identity.principals()).await?
        } else {
            false
        };
        out.push(Membership {
            id: r.id.clone(),
            alias: r.alias.clone(),
            kind: "org".into(),
            has_account: org.is_some(),
            admin,
        });
    }
    Ok(out)
}
