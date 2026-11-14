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
    ModelVersionDelete,
    ModelVersionSetTag,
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
    if let Some(op) = trace_route(method, path) {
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
        ("POST", _, Some("logged-models/search")) => Op::LoggedModelSearch,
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
            ("POST", "api/2.0/mlflow/model-versions/get-download-uri"),
            ("POST", "api/2.0/mlflow/logged-models"),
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

/// An artifact address identifies both its experiment and run before naming any file.
#[derive(Debug, PartialEq, Eq)]
pub struct ArtifactPath<'a> {
    pub experiment: &'a str,
    /// The run's id, or the trace's (`tr-…`) when `trace` is set.
    pub run: &'a str,
    pub path: &'a str,
    /// The files of a trace (`<experiment>/traces/<trace>/artifacts/…`), not of a run.
    pub trace: bool,
}

/// Parse only the run artifact root. An empty relative path is allowed for a directory listing.
#[must_use]
pub fn artifact_path(path: &str, listing: bool) -> Option<ArtifactPath<'_>> {
    let (experiment, rest) = path.split_once('/')?;
    let (trace, rest) = match rest.strip_prefix("traces/") {
        Some(after) => (true, after),
        None => (false, rest),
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
        || (trace && trace_id(run).is_none())
        || (relative.is_empty() && !listing)
        || (!relative.is_empty() && !valid_artifact_path(relative))
    {
        return None;
    }
    Some(ArtifactPath {
        experiment,
        run,
        path: relative,
        trace,
    })
}

#[cfg(test)]
mod artifact_address_tests {
    use super::*;

    #[test]
    fn run_artifact_roots_are_explicit_and_bounded() {
        assert_eq!(
            artifact_path("123/run_1/artifacts/a.txt", false),
            Some(ArtifactPath {
                experiment: "123",
                run: "run_1",
                path: "a.txt",
                trace: false
            })
        );
        assert_eq!(
            artifact_path("123/traces/tr-0f/artifacts/traces.json", false),
            Some(ArtifactPath {
                experiment: "123",
                run: "tr-0f",
                path: "traces.json",
                trace: true
            })
        );
        assert!(artifact_path("123/run_1/artifacts", true).is_some());
        for bad in [
            "123/run_1/artifacts",
            "123/run_1/other/a",
            "../run/artifacts/a",
            "123/run/artifacts/../a",
            "123/run/artifacts/%2e%2e/a",
            "123/traces/notatrace/artifacts/a",
            "123/traces/tr-0f/other/a",
        ] {
            assert!(artifact_path(bad, false).is_none(), "{bad}");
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
