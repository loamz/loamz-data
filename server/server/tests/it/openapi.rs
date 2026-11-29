//! The API document is made from the handlers' annotations (`utoipa`): none of it is written by hand.
#![allow(clippy::expect_used)]

use std::collections::BTreeSet;

use loamz_data_server::{
    kernel::openapi::unmoved,
    openapi::{COMMITTED, generated, refreshed},
};
use yaml_serde::Value;

fn committed() -> Value {
    yaml_serde::from_str(COMMITTED).expect("the committed document is YAML")
}

#[test]
fn the_document_is_what_the_annotations_say() {
    let made = refreshed().expect("the document can be made");
    assert!(
        made == committed(),
        "specs/data/v1/openapi.yaml is not what the annotations say: run `target/debug/loamz-data openapi > specs/data/v1/openapi.yaml`"
    );
}

#[test]
fn every_annotated_operation_is_named_tagged_and_says_what_it_answers() {
    let doc = serde_json::to_value(generated()).expect("the document is JSON");
    let mut ids = BTreeSet::new();
    for (path, item) in doc["paths"].as_object().expect("paths") {
        for (method, op) in item.as_object().expect("a path item") {
            let here = format!("{} {path}", method.to_uppercase());
            let id = op["operationId"].as_str().unwrap_or_default();
            assert!(!id.is_empty(), "{here} has no operation id");
            assert!(
                ids.insert(id.to_owned()),
                "{here}: operation id {id} is used twice"
            );
            assert!(
                op["tags"].as_array().is_some_and(|t| !t.is_empty()),
                "{here} has no tag"
            );
            let says = op["responses"]
                .as_object()
                .expect("responses")
                .iter()
                .any(|(status, r)| {
                    status.starts_with('2')
                        && (status == "204"
                            || (status == "202" && id == "mcp_close")
                            || r["content"].as_object().is_some_and(|c| !c.is_empty()))
                });
            assert!(says, "{here} does not say what it answers on success");
        }
    }
}

#[test]
fn no_operation_is_written_by_hand() {
    let left = unmoved(&committed());
    assert!(
        left.is_empty(),
        "{} operations are written by hand: an operation was added without annotations",
        left.len()
    );
}

#[test]
fn every_name_in_a_path_is_a_declared_path_parameter_and_every_reference_resolves() {
    let doc = serde_json::to_value(generated()).expect("the document is JSON");
    let mut problems = vec![];
    for (path, item) in doc["paths"].as_object().expect("paths") {
        let in_path: BTreeSet<&str> = path
            .split('{')
            .skip(1)
            .filter_map(|rest| rest.split('}').next())
            .collect();
        for (method, op) in item.as_object().expect("a path item") {
            let declared: BTreeSet<&str> = op["parameters"]
                .as_array()
                .map(|all| {
                    all.iter()
                        .filter(|p| p["in"] == "path")
                        .filter_map(|p| p["name"].as_str())
                        .collect()
                })
                .unwrap_or_default();
            if declared != in_path {
                problems.push(format!(
                    "{} {path}: the path names {in_path:?} but the path parameters are {declared:?}",
                    method.to_uppercase()
                ));
            }
        }
    }
    let known: BTreeSet<&str> = doc["components"]["schemas"]
        .as_object()
        .expect("schemas")
        .keys()
        .map(String::as_str)
        .collect();
    let mut refs = BTreeSet::new();
    collect_refs(&doc, &mut refs);
    for r in refs {
        if let Some(name) = r.strip_prefix("#/components/schemas/")
            && !known.contains(name)
        {
            problems.push(format!("{r} is used but not defined"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

fn collect_refs(value: &serde_json::Value, found: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, v) in map {
                if key == "$ref"
                    && let Some(r) = v.as_str()
                {
                    found.insert(r.to_owned());
                } else {
                    collect_refs(v, found);
                }
            }
        }
        serde_json::Value::Array(all) => all.iter().for_each(|v| collect_refs(v, found)),
        _ => {}
    }
}
