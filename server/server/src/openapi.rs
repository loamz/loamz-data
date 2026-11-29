//! The server's `OpenAPI` document, put together from each area's own annotations (`#[utoipa::path]` on its handlers).
//! `specs/data/v1/openapi.yaml` is what `refresh` makes of the committed text and these annotations; a test holds the two equal.

use utoipa::OpenApi as _;
use yaml_serde::Value;

use crate::{ai, compute, governance, kernel::openapi::overlay, storage, work};

/// The hand-written document, as committed. It shrinks as areas move to annotations.
pub const COMMITTED: &str = include_str!("../../../specs/data/v1/openapi.yaml");

/// Every area's annotations in one document.
#[must_use]
pub fn generated() -> utoipa::openapi::OpenApi {
    let mut doc = governance::orgs::api::Doc::openapi();
    doc.merge(governance::audit::api::Doc::openapi());
    doc.merge(governance::workspaces::api::Doc::openapi());
    doc.merge(governance::workspaces::ide::Doc::openapi());
    doc.merge(governance::iam::api::Doc::openapi());
    doc.merge(governance::catalogs::api::Doc::openapi());
    doc.merge(governance::lineage::api::Doc::openapi());
    doc.merge(governance::lifecycle::api::Doc::openapi());
    doc.merge(storage::locations::api::Doc::openapi());
    doc.merge(storage::volumes::api::Doc::openapi());
    doc.merge(storage::tables::api::Doc::openapi());
    doc.merge(compute::api::Doc::openapi());
    doc.merge(compute::events::Doc::openapi());
    doc.merge(compute::connections::api::Doc::openapi());
    doc.merge(compute::secrets::Doc::openapi());
    doc.merge(compute::knowledge::api::Doc::openapi());
    doc.merge(compute::functions::api::Doc::openapi());
    doc.merge(compute::features::api::Doc::openapi());
    doc.merge(compute::serving::api::Doc::openapi());
    doc.merge(compute::pipelines::api::Doc::openapi());
    doc.merge(compute::pipelines::overview::Doc::openapi());
    doc.merge(compute::pipelines::quality::Doc::openapi());
    doc.merge(work::alerts::api::Doc::openapi());
    doc.merge(ai::gateway::api::Doc::openapi());
    doc.merge(ai::gateway::endpoints::Doc::openapi());
    doc.merge(ai::gateway::door::Doc::openapi());
    doc.merge(ai::mcp::api::Doc::openapi());
    doc.merge(crate::kernel::system::Doc::openapi());
    doc.merge(crate::metrics::Doc::openapi());
    declare_path_parameters(&mut doc);
    doc.info = utoipa::openapi::InfoBuilder::new()
        .title("Loamz Data")
        .version("1.0.0")
        .build();
    doc
}

/// Every `{name}` in a path is a string the caller puts there. An operation that does not say so itself gets the parameter declared here,
/// so a path cannot be left without its parameters (a client generator refuses such a path); a test holds the document to it.
fn declare_path_parameters(doc: &mut utoipa::openapi::OpenApi) {
    use utoipa::openapi::{
        RefOr, Required, Type,
        path::{Parameter, ParameterBuilder, ParameterIn},
        schema::{ObjectBuilder, SchemaType},
    };
    for (path, item) in &mut doc.paths.paths {
        let names: Vec<String> = path
            .split('{')
            .skip(1)
            .filter_map(|rest| rest.split('}').next())
            .map(str::to_owned)
            .collect();
        let operations = [
            &mut item.get,
            &mut item.put,
            &mut item.post,
            &mut item.delete,
            &mut item.options,
            &mut item.head,
            &mut item.patch,
            &mut item.trace,
        ];
        for operation in operations.into_iter().flatten() {
            let parameters = operation.parameters.get_or_insert_with(Vec::new);
            for name in &names {
                let declared = parameters.iter().any(|p| {
                    matches!(p, RefOr::T(p) if p.parameter_in == ParameterIn::Path && &p.name == name)
                });
                if !declared {
                    let parameter: Parameter = ParameterBuilder::new()
                        .name(name)
                        .parameter_in(ParameterIn::Path)
                        .required(Required::True)
                        .schema(Some(
                            ObjectBuilder::new().schema_type(SchemaType::new(Type::String)),
                        ))
                        .build();
                    parameters.push(RefOr::T(parameter));
                }
            }
        }
    }
}

/// The committed document with every generated operation over its hand-written one.
///
/// # Errors
/// The committed text is not YAML, or a generated document cannot be written as YAML.
pub fn refreshed() -> Result<Value, String> {
    let mut committed: Value = yaml_serde::from_str(COMMITTED).map_err(|e| e.to_string())?;
    let text = generated().to_yaml().map_err(|e| e.to_string())?;
    let made: Value = yaml_serde::from_str(&text).map_err(|e| e.to_string())?;
    overlay(&mut committed, &made);
    // This is the reverse proxy's authorization callback, outside the SDK surface.
    committed["paths"]["/api/v1/ide/auth"]["get"]["x-internal"] = Value::Bool(true);
    // WebDAV has its own discovery protocol. SDK clients use the volume routes.
    for path in [
        "/api/v1/workspaces/{ws}/dav",
        "/api/v1/workspaces/{ws}/dav/",
        "/api/v1/workspaces/{ws}/dav/{path}",
    ] {
        for method in ["get", "put", "delete"] {
            if let Some(op) = committed["paths"][path].get_mut(method) {
                op["x-internal"] = Value::Bool(true);
            }
        }
    }
    // File downloads stream bytes as attachments.
    committed["paths"]["/api/v1/workspaces/{ws}/volumes/{id}/files/{path}"]["get"]["x-internal"] =
        Value::Bool(true);

    // The runner negotiates these endpoints as part of its own protocol.
    for path in [
        "/api/v1/agent/lease",
        "/api/v1/agent/runs/{id}/heartbeat",
        "/api/v1/agent/runs/{id}/complete",
    ] {
        committed["paths"][path]["post"]["x-internal"] = Value::Bool(true);
    }
    for (path, method) in [
        ("/api/v1/agent/serve/{run}/next", "post"),
        ("/api/v1/agent/serve/{run}/files", "get"),
        ("/api/v1/agent/serve/{run}/files/{path}", "get"),
        ("/api/v1/agent/serve/{run}/respond/{id}", "post"),
    ] {
        committed["paths"][path][method]["x-internal"] = Value::Bool(true);
    }
    for (path, method) in [
        ("/api/v1/airflow/steps", "post"),
        ("/api/v1/airflow/steps/{run_id}", "get"),
    ] {
        committed["paths"][path][method]["x-internal"] = Value::Bool(true);
    }
    // The MCP door does not implement a standalone SSE listener.
    committed["paths"]["/api/v1/workspaces/{ws}/mcp"]["get"]["x-internal"] = Value::Bool(true);
    // Clients for these protocols use their own contracts. The embedded browser
    // sessions and callbacks are tied to the workspace's host and its cookies.
    if let Some(paths) = committed["paths"].as_mapping_mut() {
        for (path, methods) in paths {
            let path = path.as_str().unwrap_or_default();
            let embedded = path.starts_with("/mlflow-ui/")
                || path.starts_with("/superset-ui/")
                || path.starts_with("/api/v1/workspaces/{ws}/mlflow-ui/")
                || path.starts_with("/api/v1/workspaces/{ws}/superset-ui/")
                || path == "/api/v1/workspaces/{ws}/mlflow/{path}";
            if embedded {
                for method in ["get", "post", "put", "patch", "delete"] {
                    if let Some(operation) = methods.get_mut(method) {
                        operation["x-internal"] = Value::Bool(true);
                    }
                }
            }
        }
    }
    Ok(committed)
}
