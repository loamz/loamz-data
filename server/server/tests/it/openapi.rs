//! The API document is made from the handlers' annotations (`utoipa`), and the areas still written by hand only shrink.
#![allow(clippy::expect_used)]

use std::collections::BTreeSet;

use loamz_data_server::{
    kernel::openapi::unmoved,
    openapi::{COMMITTED, generated, refreshed},
};
use yaml_serde::Value;

/// How many operations of `specs/data/v1/openapi.yaml` are not yet made from annotations. Lower it when an area moves; it must reach 0.
const NOT_MOVED_YET: usize = 31;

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
fn the_areas_written_by_hand_only_shrink() {
    let left = unmoved(&committed());
    assert!(
        left.len() <= NOT_MOVED_YET,
        "{} operations are written by hand, more than the {NOT_MOVED_YET} allowed: an operation was added without annotations",
        left.len()
    );
    assert!(
        left.len() == NOT_MOVED_YET,
        "{} operations are written by hand: lower NOT_MOVED_YET in tests/it/openapi.rs to {}",
        left.len(),
        left.len()
    );
}
