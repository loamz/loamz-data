//! Skills registry operations (`Kind::Skill`) over `MLflow`'s `/api/3.0/mlflow/skills` API.

use reqwest::Method;
use serde_json::{Value, json};

use super::{
    model::{self, MAX_PAGES, MAX_SEARCH, Op, PAGE},
    service::{missing, query_of, send, send_raw_json, text},
    store,
};
use crate::{
    governance::{
        audit::{model::Who, service as audit, service::Uow},
        catalogs::{
            model::{Draft, Kind, Securable},
            service as catalogs,
        },
        context::WsCtx,
        iam::service as iam,
        lineage::service as lineage,
    },
    kernel::{
        authz::{Privilege, Target},
        error::{Error, Result},
        state::App,
    },
};

const PREFIX: &str = "api/3.0/mlflow/skills";

fn kept(ctx: &WsCtx, public: &str) -> String {
    super::native::up_name(&ctx.workspace.id, public)
}

fn show_name(ctx: &WsCtx, v: &mut Value) {
    if let Some(org) = v["organization"].as_str().filter(|s| !s.is_empty())
        && let Some(public_org) = super::native::shown_name(&ctx.workspace.id, org)
    {
        v["organization"] = json!(public_org);
        return;
    }
    if let Some(up) = v["name"].as_str()
        && let Some(public) = super::native::shown_name(&ctx.workspace.id, up)
    {
        v["name"] = json!(public);
    }
}

fn show_list(ctx: &WsCtx, v: &mut Value, key: &str) {
    if let Some(items) = v[key].as_array_mut() {
        for item in items {
            show_name(ctx, item);
        }
    }
}

fn parse_skill_org_and_name(org: &str, name: &str) -> Option<[String; 3]> {
    let (cat, sch) = org.split_once('.')?;
    if cat.contains('.') || name.contains('.') || name.contains('/') {
        return None;
    }
    (crate::governance::catalogs::model::valid_name(cat)
        && crate::governance::catalogs::model::valid_name(sch)
        && crate::governance::catalogs::model::valid_name(name))
    .then(|| [cat.to_owned(), sch.to_owned(), name.to_owned()])
}

fn skill_parts_from_path_segment(given: &str) -> Option<[String; 3]> {
    if let Some(after_at) = given.strip_prefix('@') {
        let (org, name) = after_at.split_once('/')?;
        return parse_skill_org_and_name(org, name);
    }
    model::parse_full_name(given)
}

fn skill_name_in_path(path: &str) -> Result<&str> {
    let rest = path
        .strip_prefix("api/3.0/mlflow/skills/")
        .ok_or_else(missing)?;
    if let Some(after_at) = rest.strip_prefix('@') {
        let (org, more) = after_at.split_once('/').ok_or_else(missing)?;
        if org.is_empty() {
            return Err(missing());
        }
        let name = more
            .split('/')
            .next()
            .filter(|s| !s.is_empty())
            .ok_or_else(missing)?;
        let len = 1 + org.len() + 1 + name.len();
        return Ok(&rest[..len]);
    }
    rest.split('/')
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(missing)
}

fn upstream_path(ctx: &WsCtx, path: &str, given: &str) -> Result<String> {
    let rest = path
        .strip_prefix("api/3.0/mlflow/skills/")
        .ok_or_else(missing)?;
    let tail = rest.strip_prefix(given).ok_or_else(missing)?;
    if let Some(after_at) = given.strip_prefix('@') {
        let (org, name) = after_at.split_once('/').ok_or_else(missing)?;
        return Ok(format!("{PREFIX}/@{}/{name}{tail}", kept(ctx, org)));
    }
    Ok(format!("{PREFIX}/{}{tail}", kept(ctx, given)))
}

async fn quietly_may(app: &App, ctx: &WsCtx, need: Privilege, target: &Target) -> Result<bool> {
    match iam::may(
        app,
        &ctx.identity,
        &ctx.workspace.org_id,
        &ctx.sides,
        need,
        target,
    )
    .await
    {
        Ok(b) => Ok(b),
        Err(Error::NotFound(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

pub(super) async fn skill_for(
    app: &App,
    ctx: &WsCtx,
    given: &str,
    need: Privilege,
) -> Result<Securable> {
    let parts = skill_parts_from_path_segment(given).ok_or_else(missing)?;
    let path: Vec<String> = parts.to_vec();
    let (entry, target) =
        catalogs::resolve(app, &ctx.workspace.id, &ctx.workspace.org_id, &path).await?;
    if entry.kind != Kind::Skill {
        return Err(missing());
    }
    iam::require(
        app,
        &ctx.identity,
        &ctx.workspace.org_id,
        &ctx.sides,
        need,
        &target,
    )
    .await?;
    Ok(entry)
}

fn allow_fields(v: &Value, allowed: &[&str], label: &str) -> Result<()> {
    let Some(obj) = v.as_object() else {
        return Err(Error::Invalid(format!("{label} must be a JSON object")));
    };
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(Error::Invalid(format!("unknown field `{k}` in {label}")));
        }
    }
    Ok(())
}

fn validate_skill_body(op: Op, body: &Value) -> Result<()> {
    if body.is_null() {
        return Ok(());
    }
    super::mcp_servers::reject_credentials(body)?;
    match op {
        Op::SkillCreate => allow_fields(
            body,
            &["name", "organization", "description", "icons"],
            "CreateSkillRequest",
        ),
        Op::SkillUpdate => allow_fields(body, &["description", "icons"], "UpdateSkillRequest"),
        Op::SkillVersionCreate => allow_fields(
            body,
            &[
                "name",
                "organization",
                "source_type",
                "source",
                "ref",
                "subpath",
                "digest",
                "status",
            ],
            "CreateSkillVersionRequest",
        ),
        Op::SkillBulkRegister => {
            allow_fields(
                body,
                &["organization", "skills"],
                "BulkRegisterSkillsRequest",
            )?;
            if let Some(items) = body["skills"].as_array() {
                for item in items {
                    allow_fields(
                        item,
                        &[
                            "name",
                            "source_type",
                            "source",
                            "ref",
                            "subpath",
                            "digest",
                            "status",
                        ],
                        "BulkRegisterSkillRequest",
                    )?;
                }
            }
            Ok(())
        }
        Op::SkillAliasSet => allow_fields(body, &["alias", "version"], "SetSkillAliasRequest"),
        Op::SkillSetTag | Op::SkillVersionSetTag => {
            allow_fields(body, &["key", "value"], "SetTagRequest")
        }
        _ => Ok(()),
    }
}

async fn record_audit(app: &App, ctx: &WsCtx, action: &str, target: String) -> Result<()> {
    audit::record(
        app,
        &ctx.workspace.org_id,
        &Who::of(&ctx.identity),
        action,
        &target,
        "ok",
    )
    .await
}

pub(super) async fn version_create_multipart(
    app: &App,
    ctx: &WsCtx,
    path: &str,
    content_type: &str,
    body: Vec<u8>,
) -> Result<Value> {
    let given = skill_name_in_path(path)?;
    let parts = skill_parts_from_path_segment(given).ok_or_else(missing)?;
    let org = &ctx.workspace.org_id;
    let full: Vec<String> = parts.to_vec();
    let mut created_schema_id: Option<String> = None;
    if let Ok((entry, target)) = catalogs::resolve(app, &ctx.workspace.id, org, &full).await {
        if entry.kind != Kind::Skill {
            return Err(missing());
        }
        iam::require(
            app,
            &ctx.identity,
            org,
            &ctx.sides,
            Privilege::Modify,
            &target,
        )
        .await?;
    } else {
        let schema_path = vec![parts[0].clone(), parts[1].clone()];
        let (schema, target) = catalogs::resolve(app, &ctx.workspace.id, org, &schema_path).await?;
        if schema.kind != Kind::Schema {
            return Err(missing());
        }
        iam::require(
            app,
            &ctx.identity,
            org,
            &ctx.sides,
            Privilege::CreateSkill,
            &target,
        )
        .await?;
        created_schema_id = Some(schema.id);
    }
    let up = upstream_path(ctx, path, given)?;
    let mut made = send_raw_json(app, Method::POST, &up, &[], Some(content_type), body).await?;
    if let Some(schema_id) = created_schema_id {
        let upstream_id = if let Some(after_at) = given.strip_prefix('@') {
            let (org_name, name) = after_at.split_once('/').ok_or_else(missing)?;
            format!("@{}/{name}", kept(ctx, org_name))
        } else {
            kept(ctx, given)
        };
        let draft = Draft {
            kind: Kind::Skill,
            parent_id: schema_id,
            name: parts[2].clone(),
            classification: String::new(),
            placement: String::new(),
            consistency: String::new(),
            location: None,
            table: None,
        };
        let entry = catalogs::create(
            app,
            &ctx.identity,
            &ctx.workspace.id,
            org,
            &ctx.sides,
            draft,
        )
        .await?;
        store::insert(
            app.db.pool(),
            &ctx.workspace.id,
            "skill",
            &upstream_id,
            &entry.id,
            &ctx.identity.subject,
        )
        .await?;
    }
    let ver = made["version"].as_i64().unwrap_or(1);
    record_audit(
        app,
        ctx,
        "mlflow.skill.version.create",
        format!("{given} v{ver}"),
    )
    .await?;
    show_name(ctx, &mut made);
    Ok(made)
}

#[allow(clippy::too_many_lines)]
pub(super) async fn handle(
    app: &App,
    ctx: &WsCtx,
    op: Op,
    path: &str,
    query: &[(String, String)],
    body: &Value,
) -> Result<Value> {
    validate_skill_body(op, body)?;
    match op {
        Op::SkillCreate => create(app, ctx, body).await,
        Op::SkillSearch => search(app, ctx, query).await,
        Op::SkillBulkRegister => bulk_register(app, ctx, body).await,
        Op::SkillDelete => delete(app, ctx, skill_name_in_path(path)?).await,
        Op::SkillGet | Op::SkillVersionSearch | Op::SkillVersionGet | Op::SkillAliasGet => {
            let given = skill_name_in_path(path)?;
            skill_for(app, ctx, given, Privilege::Select).await?;
            let up = upstream_path(ctx, path, given)?;
            let pairs: Vec<(&str, &str)> = query
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let mut v = send(app, Method::GET, &up, &pairs, None).await?;
            show_name(ctx, &mut v);
            show_list(ctx, &mut v, "skill_versions");
            Ok(v)
        }
        Op::SkillUpdate
        | Op::SkillVersionCreate
        | Op::SkillVersionDelete
        | Op::SkillAliasSet
        | Op::SkillAliasDelete
        | Op::SkillSetTag
        | Op::SkillDeleteTag
        | Op::SkillVersionSetTag
        | Op::SkillVersionDeleteTag => {
            let given = skill_name_in_path(path)?;
            let need = if op == Op::SkillVersionDelete {
                Privilege::Manage
            } else {
                Privilege::Modify
            };
            skill_for(app, ctx, given, need).await?;
            let up = upstream_path(ctx, path, given)?;
            let method = match op {
                Op::SkillUpdate => Method::PATCH,
                Op::SkillVersionDelete
                | Op::SkillAliasDelete
                | Op::SkillDeleteTag
                | Op::SkillVersionDeleteTag => Method::DELETE,
                _ => Method::POST,
            };
            let send_body = if body.is_null() {
                None
            } else {
                let mut b = body.clone();
                if b.get("name").and_then(Value::as_str).is_some() && !given.starts_with('@') {
                    b["name"] = json!(kept(ctx, given));
                }
                if let Some(org_name) = b
                    .get("organization")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    b["organization"] = json!(kept(ctx, org_name));
                }
                Some(b)
            };
            let mut v = send(app, method, &up, &[], send_body.as_ref()).await?;
            let (action, target) = match op {
                Op::SkillUpdate => ("mlflow.skill.update", given.to_owned()),
                Op::SkillVersionCreate => (
                    "mlflow.skill.version.create",
                    format!("{given} v{}", v["version"].as_i64().unwrap_or(1)),
                ),
                Op::SkillVersionDelete => {
                    ("mlflow.skill.version.delete", format!("{given} ({path})"))
                }
                Op::SkillAliasSet => (
                    "mlflow.skill.alias.set",
                    format!(
                        "{given}@{} -> v{}",
                        body["alias"].as_str().unwrap_or(""),
                        body["version"].as_i64().unwrap_or(0)
                    ),
                ),
                Op::SkillAliasDelete => (
                    "mlflow.skill.alias.delete",
                    format!("{given}@{}", path.rsplit('/').next().unwrap_or("")),
                ),
                Op::SkillSetTag => (
                    "mlflow.skill.tag.set",
                    format!("{given} {}", body["key"].as_str().unwrap_or("")),
                ),
                Op::SkillDeleteTag => (
                    "mlflow.skill.tag.delete",
                    format!("{given} {}", path.rsplit('/').next().unwrap_or("")),
                ),
                Op::SkillVersionSetTag => (
                    "mlflow.skill.version.tag.set",
                    format!("{given} {}", body["key"].as_str().unwrap_or("")),
                ),
                _ => (
                    "mlflow.skill.version.tag.delete",
                    format!("{given} {}", path.rsplit('/').next().unwrap_or("")),
                ),
            };
            record_audit(app, ctx, action, target).await?;
            show_name(ctx, &mut v);
            Ok(v)
        }
        _ => Err(missing()),
    }
}

async fn create(app: &App, ctx: &WsCtx, body: &Value) -> Result<Value> {
    let given = text(body, "name").ok_or_else(|| Error::Invalid("name it".into()))?;
    let org_param = text(body, "organization");
    let parts = match org_param {
        Some(org_name) => parse_skill_org_and_name(org_name, given).ok_or_else(missing)?,
        None => model::parse_full_name(given).ok_or_else(missing)?,
    };
    let org = &ctx.workspace.org_id;
    let schema_path = vec![parts[0].clone(), parts[1].clone()];
    let (schema, target) = catalogs::resolve(app, &ctx.workspace.id, org, &schema_path).await?;
    if schema.kind != Kind::Schema {
        return Err(missing());
    }
    iam::require(
        app,
        &ctx.identity,
        org,
        &ctx.sides,
        Privilege::CreateSkill,
        &target,
    )
    .await?;
    let full: Vec<String> = parts.to_vec();
    if catalogs::resolve(app, &ctx.workspace.id, org, &full)
        .await
        .is_ok()
    {
        return Err(Error::Conflict(format!("{given} already exists")));
    }
    let mut upstream = body.clone();
    let (upstream_id, delete_path) = if let Some(org_name) = org_param {
        let up_org = kept(ctx, org_name);
        upstream["organization"] = json!(up_org);
        (
            format!("@{up_org}/{given}"),
            format!("{PREFIX}/@{up_org}/{given}"),
        )
    } else {
        let up_name = kept(ctx, given);
        upstream["name"] = json!(up_name);
        (up_name.clone(), format!("{PREFIX}/{up_name}"))
    };
    let mut made = send(app, Method::POST, PREFIX, &[], Some(&upstream)).await?;
    let draft = Draft {
        kind: Kind::Skill,
        parent_id: schema.id,
        name: parts[2].clone(),
        classification: String::new(),
        placement: String::new(),
        consistency: String::new(),
        location: None,
        table: None,
    };
    match catalogs::create(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        org,
        &ctx.sides,
        draft,
    )
    .await
    {
        Ok(entry) => {
            store::insert(
                app.db.pool(),
                &ctx.workspace.id,
                "skill",
                &upstream_id,
                &entry.id,
                &ctx.identity.subject,
            )
            .await?;
            record_audit(app, ctx, "mlflow.skill.create", given.to_owned()).await?;
            show_name(ctx, &mut made);
            Ok(made)
        }
        Err(e) => {
            let _ = send(app, Method::DELETE, &delete_path, &[], None).await;
            Err(e)
        }
    }
}

#[allow(clippy::too_many_lines)]
async fn bulk_register(app: &App, ctx: &WsCtx, body: &Value) -> Result<Value> {
    let org_param = text(body, "organization");
    let items = body["skills"]
        .as_array()
        .ok_or_else(|| Error::Invalid("name the skills to register".into()))?;
    let org = &ctx.workspace.org_id;
    let mut pending_create: Vec<([String; 3], String, String)> = Vec::new();
    for item in items {
        let given = text(item, "name").ok_or_else(|| Error::Invalid("name each skill".into()))?;
        let parts = match org_param {
            Some(org_name) => parse_skill_org_and_name(org_name, given).ok_or_else(missing)?,
            None => model::parse_full_name(given).ok_or_else(missing)?,
        };
        let full: Vec<String> = parts.to_vec();
        if let Ok((entry, target)) = catalogs::resolve(app, &ctx.workspace.id, org, &full).await {
            if entry.kind != Kind::Skill {
                return Err(missing());
            }
            iam::require(
                app,
                &ctx.identity,
                org,
                &ctx.sides,
                Privilege::Modify,
                &target,
            )
            .await?;
        } else {
            let schema_path = vec![parts[0].clone(), parts[1].clone()];
            let (schema, target) =
                catalogs::resolve(app, &ctx.workspace.id, org, &schema_path).await?;
            if schema.kind != Kind::Schema {
                return Err(missing());
            }
            iam::require(
                app,
                &ctx.identity,
                org,
                &ctx.sides,
                Privilege::CreateSkill,
                &target,
            )
            .await?;
            let up = if let Some(org_name) = org_param {
                format!("@{}/{given}", kept(ctx, org_name))
            } else {
                kept(ctx, given)
            };
            if !pending_create.iter().any(|(_, _, u)| u == &up) {
                pending_create.push((parts, schema.id, up));
            }
        }
    }
    let mut upstream = body.clone();
    if let Some(org_name) = org_param {
        upstream["organization"] = json!(kept(ctx, org_name));
    } else if let Some(arr) = upstream["skills"].as_array_mut() {
        for item in arr {
            if let Some(n) = item["name"].as_str() {
                item["name"] = json!(kept(ctx, n));
            }
        }
    }
    let mut made = send(
        app,
        Method::POST,
        &format!("{PREFIX}/bulk-register"),
        &[],
        Some(&upstream),
    )
    .await?;
    for (parts, schema_id, upstream_name) in pending_create {
        let draft = Draft {
            kind: Kind::Skill,
            parent_id: schema_id,
            name: parts[2].clone(),
            classification: String::new(),
            placement: String::new(),
            consistency: String::new(),
            location: None,
            table: None,
        };
        let entry = catalogs::create(
            app,
            &ctx.identity,
            &ctx.workspace.id,
            org,
            &ctx.sides,
            draft,
        )
        .await?;
        store::insert(
            app.db.pool(),
            &ctx.workspace.id,
            "skill",
            &upstream_name,
            &entry.id,
            &ctx.identity.subject,
        )
        .await?;
    }
    show_list(ctx, &mut made, "skill_versions");
    record_audit(
        app,
        ctx,
        "mlflow.skill.bulk_register",
        format!("{} skill(s)", items.len()),
    )
    .await?;
    Ok(made)
}

async fn search(app: &App, ctx: &WsCtx, query: &[(String, String)]) -> Result<Value> {
    if query_of(query, "order_by").is_some() || query_of(query, "page_token").is_some() {
        return Err(Error::Invalid(
            "searching skills by order or page is not supported".into(),
        ));
    }
    let want = query_of(query, "max_results")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100)
        .clamp(1, MAX_SEARCH);
    let filter = query_of(query, "filter_string");
    let mut out: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    let page = PAGE.to_string();
    for _ in 0..MAX_PAGES {
        let mut pairs: Vec<(&str, &str)> = vec![("max_results", page.as_str())];
        if let Some(f) = filter {
            pairs.push(("filter_string", f));
        }
        if let Some(t) = &token {
            pairs.push(("page_token", t.as_str()));
        }
        let got = send(app, Method::GET, PREFIX, &pairs, None).await?;
        for mut item in got["skills"].as_array().cloned().unwrap_or_default() {
            let Some(name) = item["name"].as_str() else {
                continue;
            };
            let parts = if let Some(org_str) =
                item["organization"].as_str().filter(|s| !s.is_empty())
            {
                let Some(public_org) = super::native::shown_name(&ctx.workspace.id, org_str) else {
                    continue;
                };
                let Some(p) = parse_skill_org_and_name(&public_org, name) else {
                    continue;
                };
                p
            } else {
                let Some(public) = super::native::shown_name(&ctx.workspace.id, name) else {
                    continue;
                };
                let Some(p) = model::parse_full_name(&public) else {
                    continue;
                };
                p
            };
            let path: Vec<String> = parts.to_vec();
            let Ok((entry, target)) =
                catalogs::resolve(app, &ctx.workspace.id, &ctx.workspace.org_id, &path).await
            else {
                continue;
            };
            if entry.kind != Kind::Skill
                || !quietly_may(app, ctx, Privilege::Select, &target).await?
            {
                continue;
            }
            show_name(ctx, &mut item);
            out.push(item);
            if out.len() == want {
                return Ok(json!({"skills": out}));
            }
        }
        token = got["next_page_token"]
            .as_str()
            .filter(|t| !t.is_empty())
            .map(str::to_owned);
        if token.is_none() {
            break;
        }
    }
    Ok(json!({"skills": out}))
}

async fn delete(app: &App, ctx: &WsCtx, given: &str) -> Result<Value> {
    let entry = skill_for(app, ctx, given, Privilege::Manage).await?;
    super::service::forget(app, &entry.id).await?;
    let org = &ctx.workspace.org_id;
    let mut uow = Uow::begin(app).await?;
    iam::forget_securable(&mut uow, org, &entry.id).await?;
    lineage::forget_securable(&mut uow, &entry.id).await?;
    catalogs::remove_row(&mut uow, org, &entry.id).await?;
    uow.commit().await?;
    record_audit(app, ctx, "mlflow.skill.delete", given.to_owned()).await?;
    Ok(json!({}))
}
