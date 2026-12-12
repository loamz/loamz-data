//! The saved model reference and resource settings of an endpoint.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{compute::model::valid_target_name, governance::catalogs::model::valid_name};

#[derive(Clone, Deserialize, Serialize, utoipa::ToSchema)]
#[schema(as = ServingDefinition)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub model: String,
    pub version: Option<String>,
    pub alias: Option<String>,
    pub compute: Option<String>,
    #[serde(default = "memory")]
    pub memory_mb: i64,
    #[serde(default = "cpu")]
    pub cpu_millis: i64,
    #[serde(default = "idle")]
    pub idle_minutes: i64,
    #[serde(default)]
    pub min_instances: u8,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// The feature views (`catalog.schema.name`) the model reads: nothing is joined for it; they are recorded in lineage when it is served.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub feature_views: Vec<String>,
}

const fn memory() -> i64 {
    1024
}

const fn cpu() -> i64 {
    1000
}

const fn idle() -> i64 {
    15
}

pub fn validate(def: &Definition) -> Result<(), &'static str> {
    let parts: Vec<_> = def.model.split('.').collect();
    if parts.len() != 3 || !parts.into_iter().all(valid_name) {
        return Err("model must be named catalog.schema.model");
    }
    match (&def.version, &def.alias) {
        (Some(version), None)
            if version.len() <= 19
                && version
                    .as_bytes()
                    .first()
                    .is_some_and(|b| matches!(b, b'1'..=b'9'))
                && version.parse::<i64>().is_ok()
                && version.bytes().all(|b| b.is_ascii_digit()) => {}
        (None, Some(alias)) if valid_name(alias) => {}
        _ => return Err("choose exactly one positive model version or model alias"),
    }
    if def
        .compute
        .as_deref()
        .is_some_and(|name| !valid_target_name(name))
    {
        return Err("invalid compute name");
    }
    if !(128..=65536).contains(&def.memory_mb) || !(100..=64000).contains(&def.cpu_millis) {
        return Err("invalid endpoint memory or CPU limit");
    }
    if !(1..=1440).contains(&def.idle_minutes) || def.min_instances > 1 {
        return Err("invalid endpoint idle time or minimum instances");
    }
    if def.feature_views.len() > 8
        || def.feature_views.iter().any(|name| {
            let parts: Vec<_> = name.split('.').collect();
            parts.len() != 3 || !parts.into_iter().all(valid_name)
        })
    {
        return Err("name at most 8 feature views, each catalog.schema.name");
    }
    if def.env.len() > 8
        || def.env.iter().any(|(key, name)| {
            !crate::compute::secrets::valid_name(name)
                || key != &crate::compute::secrets::env_name(name)
        })
    {
        return Err("env may only name workspace secrets using LOAMZ_SECRET_<NAME>");
    }
    Ok(())
}

/// The version of the model a serve run loads, fixed at its first request for files: an alias becomes a version once, so every file of the
/// run comes from one version and the endpoint's status can say which.
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Resolved {
    pub version: String,
    pub logged_model: String,
}

/// The immutable definition and the resolved ownership and model of a serve run.
#[derive(Deserialize, Serialize)]
pub(in crate::compute) struct ServeSpec {
    pub endpoint_id: String,
    pub owner: String,
    pub model_id: String,
    /// The catalog ids of the definition's feature views, checked as the owner when the run was queued.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub feature_view_ids: Vec<String>,
    pub definition: Definition,
    /// Set once, by the first call for the run's files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<Resolved>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[schema(as = ServingState)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    Stopped,
    Starting,
    Ready,
    Failed,
}
