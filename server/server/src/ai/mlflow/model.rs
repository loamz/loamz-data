//! What the gateway knows, with no database and no network: which requests exist, and how names map between Loamz and `MLflow`.

use crate::governance::catalogs::model::valid_name;

/// Everything the gateway will forward. A request that is not one of these is refused, whatever `MLflow` would have done with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Version,
    ServerInfo,
    ExperimentCreate,
    ExperimentGet,
    ExperimentGetByName,
    ExperimentSearch,
    ExperimentUpdate,
    ExperimentDelete,
    ExperimentRestore,
    ExperimentSetTag,
    ExperimentDeleteTag,
    RunCreate,
    RunGet,
    RunUpdate,
    RunDelete,
    RunRestore,
    RunLogMetric,
    RunLogParameter,
    RunLogBatch,
    RunLogInputs,
    RunSetTag,
    RunDeleteTag,
    RunSearch,
    MetricHistory,
    RunLogOutputs,
    LoggedModelCreate,
    LoggedModelGet,
    LoggedModelFinalize,
    LoggedModelDelete,
    LoggedModelSetTags,
    LoggedModelDeleteTag,
    LoggedModelParams,
    LoggedModelFiles,
    LoggedModelSearch,
    TraceCreate,
    TraceGet,
    TraceBatchGet,
    TraceSearch,
    TraceDelete,
    TraceLink,
    TraceSetTag,
    TraceDeleteTag,
    TraceAssess,
    RegisteredModelCreate,
    RegisteredModelGet,
    RegisteredModelUpdate,
    RegisteredModelDelete,
    RegisteredModelSearch,
    RegisteredModelSetTag,
    AliasGet,
    AliasSet,
    AliasDelete,
    ModelVersionCreate,
    ModelVersionGet,
    ModelVersionSearch,
    ModelVersionDownloadUri,
    ModelVersionDelete,
    ModelVersionSetTag,
    SkillCreate,
    SkillSearch,
    SkillBulkRegister,
    SkillGet,
    SkillUpdate,
    SkillDelete,
    SkillVersionCreate,
    SkillVersionSearch,
    SkillVersionGet,
    SkillVersionUpdate,
    SkillVersionDelete,
    SkillAliasGet,
    SkillAliasSet,
    SkillAliasDelete,
    SkillSetTag,
    SkillDeleteTag,
    SkillVersionSetTag,
    SkillVersionDeleteTag,
    McpServerCreate,
    McpServerSearch,
    McpServerEndpointSearchAll,
    McpServerGet,
    McpServerUpdate,
    McpServerDelete,
    McpServerVersionCreate,
    McpServerVersionSearch,
    McpServerVersionGet,
    McpServerVersionUpdate,
    McpServerVersionDelete,
    McpServerEndpointCreate,
    McpServerEndpointSearch,
    McpServerEndpointGet,
    McpServerEndpointUpdate,
    McpServerEndpointDelete,
    McpServerAliasSet,
    McpServerAliasGet,
    McpServerAliasDelete,
    McpServerSetTag,
    McpServerDeleteTag,
    McpServerVersionSetTag,
    McpServerVersionDeleteTag,
}

/// The request a method and a path (below the gateway's own address) stand for, if it is one the gateway serves.
#[must_use]
pub fn route(method: &str, path: &str) -> Option<Op> {
    let path = path.trim_matches('/');
    if path
        .split('/')
        .any(|p| p.is_empty() || p == "." || p == "..")
        && !path.is_empty()
    {
        return None;
    }
    if let Some(op) = trace_route(method, path)
        .or_else(|| logged_model_route(method, path))
        .or_else(|| skill_route(method, path))
        .or_else(|| mcp_server_route(method, path))
    {
        return Some(op);
    }
    let tracking = path.strip_prefix("api/2.0/mlflow/");
    Some(match (method, path, tracking) {
        ("GET", "version", _) => Op::Version,
        ("GET", "api/3.0/mlflow/server-info", _) => Op::ServerInfo,
        ("POST", _, Some("experiments/create")) => Op::ExperimentCreate,
        ("GET", _, Some("experiments/get")) => Op::ExperimentGet,
        ("GET", _, Some("experiments/get-by-name")) => Op::ExperimentGetByName,
        ("POST", _, Some("experiments/search")) => Op::ExperimentSearch,
        ("POST", _, Some("experiments/update")) => Op::ExperimentUpdate,
        ("POST", _, Some("experiments/delete")) => Op::ExperimentDelete,
        ("POST", _, Some("experiments/restore")) => Op::ExperimentRestore,
        ("POST", _, Some("experiments/set-experiment-tag")) => Op::ExperimentSetTag,
        ("POST", _, Some("experiments/delete-experiment-tag")) => Op::ExperimentDeleteTag,
        ("POST", _, Some("runs/create")) => Op::RunCreate,
        ("GET", _, Some("runs/get")) => Op::RunGet,
        ("POST", _, Some("runs/update")) => Op::RunUpdate,
        ("POST", _, Some("runs/delete")) => Op::RunDelete,
        ("POST", _, Some("runs/restore")) => Op::RunRestore,
        ("POST", _, Some("runs/log-metric")) => Op::RunLogMetric,
        ("POST", _, Some("runs/log-parameter")) => Op::RunLogParameter,
        ("POST", _, Some("runs/log-batch")) => Op::RunLogBatch,
        ("POST", _, Some("runs/log-inputs")) => Op::RunLogInputs,
        ("POST", _, Some("runs/set-tag")) => Op::RunSetTag,
        ("POST", _, Some("runs/delete-tag")) => Op::RunDeleteTag,
        ("POST", _, Some("runs/search")) => Op::RunSearch,
        ("GET", _, Some("metrics/get-history")) => Op::MetricHistory,
        ("POST", _, Some("runs/outputs")) => Op::RunLogOutputs,
        ("POST", _, Some("registered-models/create")) => Op::RegisteredModelCreate,
        ("GET", _, Some("registered-models/get")) => Op::RegisteredModelGet,
        ("PATCH", _, Some("registered-models/update")) => Op::RegisteredModelUpdate,
        ("DELETE", _, Some("registered-models/delete")) => Op::RegisteredModelDelete,
        ("GET", _, Some("registered-models/search")) => Op::RegisteredModelSearch,
        ("POST", _, Some("registered-models/set-tag")) => Op::RegisteredModelSetTag,
        ("GET", _, Some("registered-models/alias")) => Op::AliasGet,
        ("POST", _, Some("registered-models/alias")) => Op::AliasSet,
        ("DELETE", _, Some("registered-models/alias")) => Op::AliasDelete,
        ("POST", _, Some("model-versions/create")) => Op::ModelVersionCreate,
        ("GET", _, Some("model-versions/get")) => Op::ModelVersionGet,
        ("GET", _, Some("model-versions/search")) => Op::ModelVersionSearch,
        ("GET", _, Some("model-versions/get-download-uri")) => Op::ModelVersionDownloadUri,
        ("DELETE", _, Some("model-versions/delete")) => Op::ModelVersionDelete,
        ("POST", _, Some("model-versions/set-tag")) => Op::ModelVersionSetTag,
        _ => return None,
    })
}

/// The trace requests (both API versions): create, read, search, delete, tags, assessments and linking to a run.
fn trace_route(method: &str, path: &str) -> Option<Op> {
    if let Some(rest) = path.strip_prefix("api/3.0/mlflow/traces") {
        return match (method, rest) {
            ("POST", "") => Some(Op::TraceCreate),
            ("GET", "/get") => Some(Op::TraceGet),
            ("GET", "/batchGet") => Some(Op::TraceBatchGet),
            ("POST", "/search") => Some(Op::TraceSearch),
            ("GET", id) => trace_id(id.strip_prefix('/')?).map(|_| Op::TraceGet),
            ("POST", more) => {
                let (id, tail) = more.strip_prefix('/')?.split_once('/')?;
                (trace_id(id).is_some() && tail == "assessments").then_some(Op::TraceAssess)
            }
            _ => None,
        };
    }
    let rest = path.strip_prefix("api/2.0/mlflow/traces/")?;
    match (method, rest) {
        ("POST", "delete-traces") => Some(Op::TraceDelete),
        ("POST", "link-to-run") => Some(Op::TraceLink),
        (m, more) => {
            let (id, tail) = more.split_once('/')?;
            if trace_id(id).is_none() || tail != "tags" {
                return None;
            }
            match m {
                "PATCH" => Some(Op::TraceSetTag),
                "DELETE" => Some(Op::TraceDeleteTag),
                _ => None,
            }
        }
    }
}

/// Parses `catalog.schema/slug` or `catalog.schema.slug` into `[catalog, schema, slug]`.
#[must_use]
pub fn parse_mcp_name(name: &str) -> Option<[String; 3]> {
    if let Some((ns, slug)) = name.split_once('/') {
        let (cat, sch) = ns.split_once('.')?;
        if cat.contains('.') || slug.contains('.') || slug.contains('/') {
            return None;
        }
        return (valid_name(cat) && valid_name(sch) && valid_name(slug))
            .then(|| [cat.to_owned(), sch.to_owned(), slug.to_owned()]);
    }
    parse_full_name(name)
}

/// Splits `<mcp-name>[/<tail>]` after `api/3.0/mlflow/mcp-servers/`.
pub(super) fn split_mcp_path(rest: &str) -> Option<(&str, Option<&str>)> {
    let mut segs = rest.splitn(3, '/');
    let first = segs.next().filter(|s| !s.is_empty())?;
    match segs.next() {
        Some(second)
            if first.split('.').count() == 2
                && !matches!(second, "versions" | "endpoints" | "aliases" | "tags") =>
        {
            let name_len = first.len() + 1 + second.len();
            let tail = segs.next();
            Some((&rest[..name_len], tail))
        }
        Some(_) => {
            let (name, tail) = rest.split_once('/')?;
            Some((name, Some(tail)))
        }
        None => Some((first, None)),
    }
}

/// The MCP server registry requests (`api/3.0/mlflow/mcp-servers...`).
fn mcp_server_route(method: &str, path: &str) -> Option<Op> {
    let rest = path.strip_prefix("api/3.0/mlflow/mcp-servers")?;
    if rest.is_empty() {
        return match method {
            "POST" => Some(Op::McpServerCreate),
            "GET" => Some(Op::McpServerSearch),
            _ => None,
        };
    }
    let rest = rest.strip_prefix('/')?;
    if rest == "endpoints" {
        return (method == "GET").then_some(Op::McpServerEndpointSearchAll);
    }
    let (_, tail) = split_mcp_path(rest)?;
    match (method, tail) {
        ("GET", None) => Some(Op::McpServerGet),
        ("PATCH", None) => Some(Op::McpServerUpdate),
        ("DELETE", None) => Some(Op::McpServerDelete),
        ("POST", Some("versions")) => Some(Op::McpServerVersionCreate),
        ("GET", Some("versions")) => Some(Op::McpServerVersionSearch),
        ("POST", Some("endpoints")) => Some(Op::McpServerEndpointCreate),
        ("GET", Some("endpoints")) => Some(Op::McpServerEndpointSearch),
        ("POST", Some("aliases")) => Some(Op::McpServerAliasSet),
        ("POST", Some("tags")) => Some(Op::McpServerSetTag),
        (_, Some(more)) => {
            if let Some(ver) = more.strip_prefix("versions/") {
                if let Some((v, key)) = ver.split_once("/tags/") {
                    if !v.is_empty() && tag_key(key).is_some() && method == "DELETE" {
                        return Some(Op::McpServerVersionDeleteTag);
                    }
                    return None;
                }
                if let Some(v) = ver.strip_suffix("/tags") {
                    if !v.is_empty() && !v.contains('/') && method == "POST" {
                        return Some(Op::McpServerVersionSetTag);
                    }
                    return None;
                }
                if !ver.is_empty() && !ver.contains('/') {
                    return match method {
                        "GET" => Some(Op::McpServerVersionGet),
                        "PATCH" => Some(Op::McpServerVersionUpdate),
                        "DELETE" => Some(Op::McpServerVersionDelete),
                        _ => None,
                    };
                }
                return None;
            }
            if let Some(ep) = more.strip_prefix("endpoints/") {
                if !ep.is_empty() && !ep.contains('/') {
                    return match method {
                        "GET" => Some(Op::McpServerEndpointGet),
                        "PATCH" => Some(Op::McpServerEndpointUpdate),
                        "DELETE" => Some(Op::McpServerEndpointDelete),
                        _ => None,
                    };
                }
                return None;
            }
            if let Some(alias) = more.strip_prefix("aliases/") {
                if !alias.is_empty() && !alias.contains('/') {
                    return match method {
                        "GET" => Some(Op::McpServerAliasGet),
                        "DELETE" => Some(Op::McpServerAliasDelete),
                        _ => None,
                    };
                }
                return None;
            }
            if let Some(key) = more.strip_prefix("tags/")
                && tag_key(key).is_some()
                && method == "DELETE"
            {
                return Some(Op::McpServerDeleteTag);
            }
            None
        }
        _ => None,
    }
}

/// The skill registry requests (`api/3.0/mlflow/skills...`).
fn skill_route(method: &str, path: &str) -> Option<Op> {
    let rest = path.strip_prefix("api/3.0/mlflow/skills")?;
    if rest.is_empty() {
        return match method {
            "POST" => Some(Op::SkillCreate),
            "GET" => Some(Op::SkillSearch),
            _ => None,
        };
    }
    let rest = rest.strip_prefix('/')?;
    if rest == "bulk-register" {
        return (method == "POST").then_some(Op::SkillBulkRegister);
    }
    let (name, tail) = if let Some(after_at) = rest.strip_prefix('@') {
        let (org, more) = after_at.split_once('/')?;
        if org.is_empty() {
            return None;
        }
        match more.split_once('/') {
            Some((n, t)) => {
                let full_len = 1 + org.len() + 1 + n.len();
                (&rest[..full_len], Some(t))
            }
            None => (rest, None),
        }
    } else {
        match rest.split_once('/') {
            Some((n, t)) => (n, Some(t)),
            None => (rest, None),
        }
    };
    if name.is_empty() {
        return None;
    }
    match (method, tail) {
        ("GET", None) => Some(Op::SkillGet),
        ("PATCH", None) => Some(Op::SkillUpdate),
        ("DELETE", None) => Some(Op::SkillDelete),
        ("POST", Some("versions")) => Some(Op::SkillVersionCreate),
        ("GET", Some("versions")) => Some(Op::SkillVersionSearch),
        ("POST", Some("aliases")) => Some(Op::SkillAliasSet),
        ("POST", Some("tags")) => Some(Op::SkillSetTag),
        (_, Some(more)) => {
            if let Some(ver) = more.strip_prefix("versions/") {
                if let Some((v, key)) = ver.split_once("/tags/") {
                    if !v.is_empty() && tag_key(key).is_some() && method == "DELETE" {
                        return Some(Op::SkillVersionDeleteTag);
                    }
                    return None;
                }
                if let Some(v) = ver.strip_suffix("/tags") {
                    if !v.is_empty() && !v.contains('/') && method == "POST" {
                        return Some(Op::SkillVersionSetTag);
                    }
                    return None;
                }
                if !ver.is_empty() && !ver.contains('/') {
                    return match method {
                        "GET" => Some(Op::SkillVersionGet),
                        "PATCH" => Some(Op::SkillVersionUpdate),
                        "DELETE" => Some(Op::SkillVersionDelete),
                        _ => None,
                    };
                }
                return None;
            }
            if let Some(alias) = more.strip_prefix("aliases/") {
                if !alias.is_empty() && !alias.contains('/') {
                    return match method {
                        "GET" => Some(Op::SkillAliasGet),
                        "DELETE" => Some(Op::SkillAliasDelete),
                        _ => None,
                    };
                }
                return None;
            }
            if let Some(key) = more.strip_prefix("tags/")
                && tag_key(key).is_some()
                && method == "DELETE"
            {
                return Some(Op::SkillDeleteTag);
            }
            None
        }
        _ => None,
    }
}

/// The logged-model requests, which carry the model's id in the path (`api/2.0/mlflow/logged-models/m-…`).
fn logged_model_route(method: &str, path: &str) -> Option<Op> {
    let rest = path.strip_prefix("api/2.0/mlflow/logged-models")?;
    if rest.is_empty() {
        return (method == "POST").then_some(Op::LoggedModelCreate);
    }
    let rest = rest.strip_prefix('/')?;
    if rest == "search" {
        return (method == "POST").then_some(Op::LoggedModelSearch);
    }
    let (id, tail) = match rest.split_once('/') {
        Some((id, tail)) => (id, Some(tail)),
        None => (rest, None),
    };
    logged_model_id(id)?;
    match (method, tail) {
        ("GET", None) => Some(Op::LoggedModelGet),
        ("PATCH", None) => Some(Op::LoggedModelFinalize),
        ("DELETE", None) => Some(Op::LoggedModelDelete),
        ("PATCH", Some("tags")) => Some(Op::LoggedModelSetTags),
        ("POST", Some("params")) => Some(Op::LoggedModelParams),
        ("GET", Some("artifacts/directories")) => Some(Op::LoggedModelFiles),
        ("DELETE", Some(more)) => {
            tag_key(more.strip_prefix("tags/")?).map(|_| Op::LoggedModelDeleteTag)
        }
        _ => None,
    }
}

/// A logged model's id in an address: `m-` and hex, as the standard client makes them.
#[must_use]
pub fn logged_model_id(s: &str) -> Option<&str> {
    let hex = s.strip_prefix("m-")?;
    (!hex.is_empty() && hex.len() <= 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(s)
}

/// The logged model a model version's `source` names: `models:/m-…`, which is what the gateway writes and what `MLflow` keeps (its registry
/// stores no model id beside it).
#[must_use]
pub fn model_of_source(source: &str) -> Option<&str> {
    source.strip_prefix("models:/").and_then(logged_model_id)
}

/// `MLflow`'s numbers for the two final statuses of a logged model.
pub const READY: i64 = 2;
pub const FAILED: i64 = 3;

/// The final status a client finalizes a model with: a number, the text of one, or the name `MLflow`'s client sends (`LOGGED_MODEL_READY`,
/// `LOGGED_MODEL_UPLOAD_FAILED`). Anything else (still pending, or unknown) is not a way to finish a model.
#[must_use]
pub fn finalize_status(v: &serde_json::Value) -> Option<i64> {
    let n = match v {
        serde_json::Value::Number(n) => n.as_i64()?,
        serde_json::Value::String(s) => match s.as_str() {
            "LOGGED_MODEL_READY" => READY,
            "LOGGED_MODEL_UPLOAD_FAILED" => FAILED,
            other => other.parse().ok()?,
        },
        _ => return None,
    };
    matches!(n, READY | FAILED).then_some(n)
}

/// The logged model an address names, for the requests that carry it in the path.
#[must_use]
pub fn logged_model_in_path(path: &str) -> Option<&str> {
    path.strip_prefix("api/2.0/mlflow/logged-models/")?
        .split('/')
        .next()
        .and_then(logged_model_id)
}

/// The tag a delete names at the end of a logged model's address: plain characters only, so it can be passed on as one path segment.
#[must_use]
pub fn tag_key(s: &str) -> Option<&str> {
    (!s.is_empty()
        && s.len() <= 250
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b' ' | b':')))
    .then_some(s)
}

/// The tag a logged model's delete-tag address names.
#[must_use]
pub fn tag_in_path(path: &str) -> Option<&str> {
    tag_key(path.rsplit_once("/tags/")?.1)
}

/// A trace's id in an address: `tr-` and hex, as the standard client makes them.
#[must_use]
pub fn trace_id(s: &str) -> Option<&str> {
    let hex = s.strip_prefix("tr-")?;
    (!hex.is_empty() && hex.len() <= 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(s)
}

/// The trace an address names, for the requests that carry it in the path.
#[must_use]
pub fn trace_in_path(path: &str) -> Option<&str> {
    path.split('/').find_map(trace_id)
}

/// A request for a run's files, which the gateway serves itself: `MLflow` never sees it.
#[derive(Debug, PartialEq, Eq)]
pub enum ArtifactCall<'a> {
    List,
    Get(&'a str),
    Put(&'a str),
    Delete(&'a str),
}

const ARTIFACT_ROOT: &str = "api/2.0/mlflow-artifacts/artifacts";

/// The files request a method and a path stand for, if it is one. Multipart, presigned and every other artifact address are not.
#[must_use]
pub fn artifact_route<'a>(method: &str, path: &'a str) -> Option<ArtifactCall<'a>> {
    let rest = path.strip_prefix(ARTIFACT_ROOT)?;
    if rest.is_empty() {
        return (method == "GET").then_some(ArtifactCall::List);
    }
    let file = rest.strip_prefix('/')?;
    match method {
        "GET" => Some(ArtifactCall::Get(file)),
        "PUT" => Some(ArtifactCall::Put(file)),
        "DELETE" => Some(ArtifactCall::Delete(file)),
        _ => None,
    }
}

/// An experiment is named `catalog.schema.name`, as a table is: three plain names.
#[must_use]
pub fn parse_full_name(name: &str) -> Option<[String; 3]> {
    let mut parts = name.split('.');
    let (a, b, c) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || ![a, b, c].iter().all(|p| valid_name(p)) {
        return None;
    }
    Some([a.to_owned(), b.to_owned(), c.to_owned()])
}

/// The name `MLflow` keeps: made unique per workspace, so two workspaces can each have `main.ml.churn`. A dot separates them, because
/// `MLflow` refuses `:` and `/` in a registered model's name.
#[must_use]
pub fn upstream_name(workspace: &str, full: &str) -> String {
    format!("{workspace}.{full}")
}

/// The name a person sees, from the name `MLflow` keeps. None: it is another workspace's.
#[must_use]
pub fn public_name(workspace: &str, upstream: &str) -> Option<String> {
    upstream
        .strip_prefix(workspace)
        .and_then(|rest| rest.strip_prefix('.'))
        .map(str::to_owned)
}

/// A prompt is a registered model that `MLflow` marks with this tag; it is its own kind of catalog object here.
pub const PROMPT_TAG: &str = "mlflow.prompt.is_prompt";

/// Whether tags in `MLflow`'s list form (`[{"key", "value"}]`) mark a prompt.
#[must_use]
pub fn is_prompt(tags: &serde_json::Value) -> bool {
    tags.as_array().is_some_and(|all| {
        all.iter()
            .any(|t| t["key"] == PROMPT_TAG && t["value"] == "true")
    })
}

/// The most experiments one search returns, and how many upstream pages it may read to fill that.
pub const MAX_SEARCH: usize = 1000;
pub const PAGE: usize = 100;
pub const MAX_PAGES: usize = 20;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_listed_requests_exist() {
        assert_eq!(
            route("POST", "api/2.0/mlflow/experiments/create"),
            Some(Op::ExperimentCreate)
        );
        assert_eq!(route("GET", "api/2.0/mlflow/runs/get"), Some(Op::RunGet));
        assert_eq!(route("GET", "/version/"), Some(Op::Version));
        assert_eq!(
            route("PATCH", "api/2.0/mlflow/registered-models/update"),
            Some(Op::RegisteredModelUpdate)
        );
        assert_eq!(
            route("DELETE", "api/2.0/mlflow/registered-models/alias"),
            Some(Op::AliasDelete)
        );
        // The right path with the wrong method, anything MLflow also has, and anything that tries a trick.
        for (m, p) in [
            ("GET", "api/2.0/mlflow/experiments/create"),
            ("POST", "api/2.0/mlflow/runs/get"),
            ("DELETE", "api/2.0/mlflow/runs/get"),
            ("GET", "api/2.0/mlflow/registered-models/create"),
            ("POST", "api/2.0/mlflow/registered-models/rename"),
            ("PUT", "api/2.0/mlflow/logged-models"),
            ("GET", "api/2.0/mlflow/logged-models"),
            ("GET", "api/2.0/mlflow/logged-models/search"),
            ("GET", "api/2.0/mlflow/logged-models/m-0f/artifacts"),
            ("POST", "api/2.0/mlflow/logged-models/m-0f"),
            ("PATCH", "api/2.0/mlflow/logged-models/m-0f/params"),
            ("GET", "api/2.0/mlflow/logged-models/other"),
            ("GET", "api/2.0/mlflow/logged-models/m-0g"),
            ("GET", "api/2.0/mlflow/logged-models/m-"),
            ("GET", "api/2.0/mlflow/logged-models/m-0f/params"),
            ("GET", "api/2.0/mlflow/logged-models/m-0f/tags"),
            ("DELETE", "api/2.0/mlflow/logged-models/m-0f/tags"),
            ("DELETE", "api/2.0/mlflow/logged-models/m-0f/tags/"),
            ("DELETE", "api/2.0/mlflow/logged-models/m-0f/tags/a/b"),
            ("DELETE", "api/2.0/mlflow/logged-models/m-0f/tags/.."),
            ("DELETE", "api/2.0/mlflow/logged-models/m-0f/tags/a%2Fb"),
            (
                "DELETE",
                "api/2.0/mlflow/logged-models/m-0f/artifacts/directories",
            ),
            ("GET", "ajax-api/2.0/mlflow/logged-models/m-0f"),
            ("GET", "api/3.0/mlflow/logged-models/m-0f"),
            ("POST", "api/2.0/mlflow/model-versions/get-download-uri"),
            ("GET", "api/2.0/mlflow/runs/outputs"),
            ("POST", "api/2.0/mlflow/runs/log-model"),
            ("POST", "api/2.0/mlflow/model-versions/transition-stage"),
            (
                "POST",
                "api/2.0/mlflow/registered-models/get-latest-versions",
            ),
            ("GET", "ajax-api/2.0/mlflow/experiments/get"),
            ("POST", "api/2.0/mlflow/experiments/create/../delete"),
            ("POST", "api/2.0/mlflow/experiments//create"),
            ("GET", "api/2.0/mlflow-artifacts/artifacts"),
            // Evaluation datasets, scorers and an outside judge are not served (a dataset is a table here; a judge needs egress).
            ("POST", "api/3.0/mlflow/datasets/create"),
            ("GET", "api/3.0/mlflow/datasets/d-0123"),
            ("POST", "api/3.0/mlflow/datasets/d-0123/records"),
            ("POST", "api/3.0/mlflow/scorers/register"),
            ("POST", "api/3.0/mlflow/gateway/invoke"),
            // MLflow's own jobs: running a scorer, scoring live traces on a schedule, optimising a prompt.
            ("POST", "api/3.0/mlflow/scorer/invoke"),
            ("PUT", "api/3.0/mlflow/scorers/online-config"),
            ("POST", "api/3.0/mlflow/prompt-optimization/jobs"),
            ("POST", "graphql"),
            ("GET", ""),
            ("GET", "api/2.0/mlflow/experiments/get/extra"),
        ] {
            assert_eq!(route(m, p), None, "{m} {p}");
        }
    }

    #[test]
    fn a_prompt_is_a_registered_model_with_the_prompt_tag() {
        assert!(is_prompt(
            &serde_json::json!([{"key": "a", "value": "b"}, {"key": PROMPT_TAG, "value": "true"}])
        ));
        assert!(!is_prompt(
            &serde_json::json!([{"key": PROMPT_TAG, "value": "false"}])
        ));
        assert!(!is_prompt(&serde_json::json!(null)));
    }

    #[test]
    fn names_are_three_plain_parts_and_are_kept_apart_by_workspace() {
        assert_eq!(
            parse_full_name("main.ml.churn"),
            Some(["main".into(), "ml".into(), "churn".into()])
        );
        for bad in [
            "churn",
            "main.churn",
            "a.b.c.d",
            "Main.ml.churn",
            "a..c",
            "a.b.c d",
            "",
        ] {
            assert_eq!(parse_full_name(bad), None, "{bad}");
        }
        let kept = upstream_name("w1", "main.ml.churn");
        assert_eq!(kept, "w1.main.ml.churn");
        assert_eq!(public_name("w1", &kept).as_deref(), Some("main.ml.churn"));
        assert_eq!(
            public_name("w2", &kept),
            None,
            "another workspace's experiment is not ours"
        );
        assert_eq!(
            public_name("w", "w1:main.ml.churn"),
            None,
            "a workspace id that is a prefix of another"
        );
    }
}

/// A relative artifact path, with no encoded or ambiguous segments.
#[must_use]
pub fn valid_artifact_path(path: &str) -> bool {
    let mut count = 0;
    for part in path.split('/') {
        count += 1;
        if count > 8 || part.is_empty() || part.len() > 255 || part == "." || part == ".." {
            return false;
        }
        if !part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b' '))
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod artifact_path_tests {
    use super::valid_artifact_path;

    #[test]
    fn paths_are_plain_bounded_segments() {
        for good in ["a.txt", "dir/file 1.json", "a/b/c/d/e/f/g/h"] {
            assert!(valid_artifact_path(good), "{good}");
        }
        for bad in [
            "",
            ".",
            "..",
            "a/../b",
            "a/%2e%2e/b",
            "a\\b",
            "a\0b",
            "a//b",
            "/a",
            "a/",
            "a/b/c/d/e/f/g/h/i",
            &"a".repeat(256),
        ] {
            assert!(!valid_artifact_path(bad), "{bad:?}");
        }
    }
}

/// The address of a file below the workspace prefix, if it has one. `MLflow` with its own workspaces (proposal 0013) puts `workspaces/<id>/` in
/// front of every address it hands a client; only this workspace's own is accepted, and an address with none is the same file.
#[must_use]
pub fn unscoped<'a>(workspace: &str, path: &'a str) -> Option<&'a str> {
    match path.strip_prefix("workspaces/") {
        None => Some(path),
        Some(rest) => rest.strip_prefix(workspace)?.strip_prefix('/'),
    }
}

/// What holds a set of files: a run, a trace, or a logged model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    Run,
    Trace,
    Model,
}

/// An artifact address identifies both its experiment and the holder of the files before naming any file.
#[derive(Debug, PartialEq, Eq)]
pub struct ArtifactPath<'a> {
    pub experiment: &'a str,
    /// The run's id, the trace's (`tr-…`) or the logged model's (`m-…`), by `holder`.
    pub run: &'a str,
    pub path: &'a str,
    /// The files of a run, of a trace (`<experiment>/traces/<trace>/artifacts/…`) or of a logged model (`<experiment>/models/<m-id>/artifacts/…`).
    pub holder: Holder,
}

/// Parse only the artifact roots. An empty relative path is allowed for a directory listing.
#[must_use]
pub fn artifact_path(path: &str, listing: bool) -> Option<ArtifactPath<'_>> {
    let (experiment, rest) = path.split_once('/')?;
    let (holder, rest) = if let Some(after) = rest.strip_prefix("traces/") {
        (Holder::Trace, after)
    } else if let Some(after) = rest.strip_prefix("models/") {
        (Holder::Model, after)
    } else {
        (Holder::Run, rest)
    };
    let (run, rest) = rest.split_once('/')?;
    let relative = if rest == "artifacts" {
        ""
    } else {
        rest.strip_prefix("artifacts/")?
    };
    let safe_id = |s: &str| {
        !s.is_empty()
            && s.len() <= 128
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if !safe_id(experiment)
        || !safe_id(run)
        || (holder == Holder::Trace && trace_id(run).is_none())
        || (holder == Holder::Model && logged_model_id(run).is_none())
        || (relative.is_empty() && !listing)
        || (!relative.is_empty() && !valid_artifact_path(relative))
    {
        return None;
    }
    Some(ArtifactPath {
        experiment,
        run,
        path: relative,
        holder,
    })
}

#[cfg(test)]
mod artifact_address_tests {
    use super::*;

    #[test]
    fn a_workspace_prefix_is_only_this_workspaces_own() {
        assert_eq!(unscoped("w1", "1/r/artifacts/a"), Some("1/r/artifacts/a"));
        assert_eq!(
            unscoped("w1", "workspaces/w1/1/r/artifacts/a"),
            Some("1/r/artifacts/a")
        );
        for other in [
            "workspaces/w2/1/r/artifacts/a",
            "workspaces/w1",
            "workspaces/w1x/1/a",
            "workspaces//1/a",
            "workspaces/",
        ] {
            assert_eq!(unscoped("w1", other), None, "{other}");
        }
    }

    #[test]
    fn run_artifact_roots_are_explicit_and_bounded() {
        assert_eq!(
            artifact_path("123/run_1/artifacts/a.txt", false),
            Some(ArtifactPath {
                experiment: "123",
                run: "run_1",
                path: "a.txt",
                holder: Holder::Run
            })
        );
        assert_eq!(
            artifact_path("123/traces/tr-0f/artifacts/traces.json", false),
            Some(ArtifactPath {
                experiment: "123",
                run: "tr-0f",
                path: "traces.json",
                holder: Holder::Trace
            })
        );
        assert_eq!(
            artifact_path("123/models/m-0f/artifacts/model/MLmodel", false),
            Some(ArtifactPath {
                experiment: "123",
                run: "m-0f",
                path: "model/MLmodel",
                holder: Holder::Model
            })
        );
        assert!(artifact_path("123/models/m-0f/artifacts", true).is_some());
        assert!(artifact_path("123/run_1/artifacts", true).is_some());
        for bad in [
            "123/run_1/artifacts",
            "123/run_1/other/a",
            "../run/artifacts/a",
            "123/run/artifacts/../a",
            "123/run/artifacts/%2e%2e/a",
            "123/traces/notatrace/artifacts/a",
            "123/traces/tr-0f/other/a",
            "123/models/notamodel/artifacts/a",
            "123/models/m-0g/artifacts/a",
            "123/models/m-0f/other/a",
            "123/models/m-0f/artifacts/../a",
            "123/models/artifacts/a",
        ] {
            assert!(artifact_path(bad, false).is_none(), "{bad}");
        }
    }
}

#[cfg(test)]
mod logged_model_route_tests {
    use super::*;

    #[test]
    fn a_logged_models_requests_carry_its_id_in_the_path() {
        let base = "api/2.0/mlflow/logged-models";
        let id = "m-0fa1";
        for (method, path, op) in [
            ("POST", base.to_owned(), Op::LoggedModelCreate),
            ("POST", format!("{base}/search"), Op::LoggedModelSearch),
            ("GET", format!("{base}/{id}"), Op::LoggedModelGet),
            ("PATCH", format!("{base}/{id}"), Op::LoggedModelFinalize),
            ("DELETE", format!("{base}/{id}"), Op::LoggedModelDelete),
            ("PATCH", format!("{base}/{id}/tags"), Op::LoggedModelSetTags),
            (
                "DELETE",
                format!("{base}/{id}/tags/mlflow.note"),
                Op::LoggedModelDeleteTag,
            ),
            ("POST", format!("{base}/{id}/params"), Op::LoggedModelParams),
            (
                "GET",
                format!("{base}/{id}/artifacts/directories"),
                Op::LoggedModelFiles,
            ),
            (
                "POST",
                "api/2.0/mlflow/runs/outputs".to_owned(),
                Op::RunLogOutputs,
            ),
            (
                "GET",
                "api/2.0/mlflow/model-versions/get-download-uri".to_owned(),
                Op::ModelVersionDownloadUri,
            ),
        ] {
            assert_eq!(route(method, &path), Some(op), "{method} {path}");
        }
        assert_eq!(
            logged_model_in_path(&format!("{base}/{id}/params")),
            Some(id)
        );
        assert_eq!(logged_model_in_path(&format!("{base}/search")), None);
        assert_eq!(
            tag_in_path(&format!("{base}/{id}/tags/mlflow.note")),
            Some("mlflow.note")
        );
        assert_eq!(logged_model_in_path("api/2.0/mlflow/runs/get"), None);
    }

    #[test]
    fn only_a_logged_models_address_is_a_versions_source() {
        assert_eq!(model_of_source("models:/m-0f"), Some("m-0f"));
        for bad in [
            "models:/nyc.main.m/1",
            "models:/m-0f/x",
            "models://m-0f",
            "runs:/m-0f",
            "m-0f",
            "",
        ] {
            assert_eq!(model_of_source(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_model_is_finished_as_ready_or_failed_only() {
        use serde_json::json;
        for (given, want) in [
            (json!(2), Some(READY)),
            (json!("2"), Some(READY)),
            (json!("LOGGED_MODEL_READY"), Some(READY)),
            (json!(3), Some(FAILED)),
            (json!("LOGGED_MODEL_UPLOAD_FAILED"), Some(FAILED)),
            (json!(1), None),
            (json!(0), None),
            (json!("LOGGED_MODEL_PENDING"), None),
            (json!("READY"), None),
            (json!(null), None),
            (json!(2.5), None),
            (json!([2]), None),
        ] {
            assert_eq!(finalize_status(&given), want, "{given}");
        }
    }
}

#[cfg(test)]
mod artifact_route_tests {
    use super::*;

    #[test]
    fn only_listing_reading_writing_and_deleting_files_exist() {
        let root = "api/2.0/mlflow-artifacts/artifacts";
        assert_eq!(artifact_route("GET", root), Some(ArtifactCall::List));
        assert_eq!(
            artifact_route("PUT", &format!("{root}/1/r/artifacts/a.txt")),
            Some(ArtifactCall::Put("1/r/artifacts/a.txt"))
        );
        assert_eq!(
            artifact_route("DELETE", &format!("{root}/1/r/artifacts/a")),
            Some(ArtifactCall::Delete("1/r/artifacts/a"))
        );
        for (m, p) in [
            ("POST", root.to_owned()),
            ("PUT", root.to_owned()),
            ("POST", format!("{root}/mpu/create/1/r/artifacts/a")),
            ("GET", "api/2.0/mlflow-artifacts/other".to_owned()),
            ("GET", format!("{root}x/1")),
        ] {
            // Anything reached must still fail the address check.
            if let Some(ArtifactCall::Get(f) | ArtifactCall::Put(f) | ArtifactCall::Delete(f)) =
                artifact_route(m, &p)
            {
                assert!(artifact_path(f, false).is_none(), "{m} {p}");
            }
        }
        assert_eq!(artifact_route("POST", root), None);
        assert_eq!(artifact_route("GET", &format!("{root}x")), None);
    }
}
