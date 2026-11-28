//! Skills registry operations (`Kind::Skill`) over MLflow's `/api/3.0/mlflow/skills` API.

use reqwest::Method;
use serde_json::{Value, json};

use super::{
    model::{self, MAX_PAGES, MAX_SEARCH, Op, PAGE},
    service::{missing, query_of, send, send_raw_json, text},
    store,
};
use crate::{
    governance::{
        audit::service::Uow,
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

fn skill_name_in_path(path: &str) -> Result<&str> {
    let rest = path
        .strip_prefix("api/3.0/mlflow/skills/")
        .ok_or_else(missing)?;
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

async fn skill_for(app: &App, ctx: &WsCtx, given: &str, need: Privilege) -> Result<Securable> {
    let parts = model::parse_full_name(given).ok_or_else(missing)?;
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

fn reject_organization(body: &Value) -> Result<()> {
    if text(body, "organization").is_some() {
        return Err(Error::Invalid(
            "organizations are not used; name the skill catalog.schema.name".into(),
        ));
    }
    Ok(())
}

pub(super) async fn version_create_multipart(
    app: &App,
    ctx: &WsCtx,
    path: &str,
    content_type: &str,
    body: Vec<u8>,
) -> Result<Value> {
    let given = skill_name_in_path(path)?;
    skill_for(app, ctx, given, Privilege::Modify).await?;
    let up = upstream_path(ctx, path, given)?;
    let mut made = send_raw_json(app, Method::POST, &up, &[], Some(content_type), body).await?;
    show_name(ctx, &mut made);
    Ok(made)
}

pub(super) async fn handle(
    app: &App,
    ctx: &WsCtx,
    op: Op,
    path: &str,
    query: &[(String, String)],
    body: &Value,
) -> Result<Value> {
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
        | Op::SkillVersionUpdate
        | Op::SkillVersionDelete
        | Op::SkillAliasSet
        | Op::SkillAliasDelete
        | Op::SkillSetTag
        | Op::SkillDeleteTag
        | Op::SkillVersionSetTag
        | Op::SkillVersionDeleteTag => {
            let given = skill_name_in_path(path)?;
            skill_for(app, ctx, given, Privilege::Modify).await?;
            let up = upstream_path(ctx, path, given)?;
            let method = match op {
                Op::SkillUpdate | Op::SkillVersionUpdate => Method::PATCH,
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
                if b.get("name").and_then(Value::as_str).is_some() {
                    b["name"] = json!(kept(ctx, given));
                }
                if b.get("organization").is_some() {
                    reject_organization(&b)?;
                }
                Some(b)
            };
            let mut v = send(app, method, &up, &[], send_body.as_ref()).await?;
            show_name(ctx, &mut v);
            Ok(v)
        }
        _ => Err(missing()),
    }
}

async fn create(app: &App, ctx: &WsCtx, body: &Value) -> Result<Value> {
    reject_organization(body)?;
    let given = text(body, "name").ok_or_else(|| Error::Invalid("name it".into()))?;
    let parts = model::parse_full_name(given).ok_or_else(missing)?;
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
    let upstream_name = kept(ctx, given);
    let mut upstream = body.clone();
    upstream["name"] = json!(upstream_name);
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
                &upstream_name,
                &entry.id,
                &ctx.identity.subject,
            )
            .await?;
            show_name(ctx, &mut made);
            Ok(made)
        }
        Err(e) => {
            let _ = send(
                app,
                Method::DELETE,
                &format!("{PREFIX}/{upstream_name}"),
                &[],
                None,
            )
            .await;
            Err(e)
        }
    }
}

async fn bulk_register(app: &App, ctx: &WsCtx, body: &Value) -> Result<Value> {
    reject_organization(body)?;
    let items = body["skills"]
        .as_array()
        .ok_or_else(|| Error::Invalid("name the skills to register".into()))?;
    let org = &ctx.workspace.org_id;
    let mut pending_create: Vec<([String; 3], String, String)> = Vec::new();
    for item in items {
        let given = text(item, "name").ok_or_else(|| Error::Invalid("name each skill".into()))?;
        let parts = model::parse_full_name(given).ok_or_else(missing)?;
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
            let up = kept(ctx, given);
            if !pending_create.iter().any(|(_, _, u)| u == &up) {
                pending_create.push((parts, schema.id, up));
            }
        }
    }
    let mut upstream = body.clone();
    if let Some(arr) = upstream["skills"].as_array_mut() {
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
            let Some(public) = item["name"]
                .as_str()
                .and_then(|n| super::native::shown_name(&ctx.workspace.id, n))
            else {
                continue;
            };
            let Some(parts) = model::parse_full_name(&public) else {
                continue;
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
    Ok(json!({}))
}
