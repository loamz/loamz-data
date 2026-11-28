//! Iceberg v2 manifests for the server's unpartitioned system tables.

use apache_avro::{Reader, Schema, Writer, types::Value};
use serde_json::Value as Json;

use crate::kernel::error::{Error, Result};

const MANIFEST: &str = r#"{"type":"record","name":"manifest_entry","fields":[
 {"name":"status","type":"int","field-id":0},
 {"name":"snapshot_id","type":["null","long"],"default":null,"field-id":1},
 {"name":"sequence_number","type":["null","long"],"default":null,"field-id":3},
 {"name":"file_sequence_number","type":["null","long"],"default":null,"field-id":4},
 {"name":"data_file","field-id":2,"type":{"type":"record","name":"r2","fields":[
  {"name":"content","type":"int","field-id":134},
  {"name":"file_path","type":"string","field-id":100},
  {"name":"file_format","type":"string","field-id":101},
  {"name":"partition","field-id":102,"type":{"type":"record","name":"r102","fields":[]}},
  {"name":"record_count","type":"long","field-id":103},
  {"name":"file_size_in_bytes","type":"long","field-id":104}
 ]}}
]}"#;

const MANIFEST_LIST: &str = r#"{"type":"record","name":"manifest_file","fields":[
 {"name":"manifest_path","type":"string","field-id":500},
 {"name":"manifest_length","type":"long","field-id":501},
 {"name":"partition_spec_id","type":"int","field-id":502},
 {"name":"content","type":"int","field-id":517},
 {"name":"sequence_number","type":"long","field-id":515},
 {"name":"min_sequence_number","type":"long","field-id":516},
 {"name":"added_snapshot_id","type":"long","field-id":503},
 {"name":"added_files_count","type":"int","field-id":504},
 {"name":"existing_files_count","type":"int","field-id":505},
 {"name":"deleted_files_count","type":"int","field-id":506},
 {"name":"added_rows_count","type":"long","field-id":512},
 {"name":"existing_rows_count","type":"long","field-id":513},
 {"name":"deleted_rows_count","type":"long","field-id":514}
]}"#;

fn record<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Record(
        fields
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

fn avro(error: &apache_avro::Error) -> Error {
    Error::Internal(format!("system table Avro: {error}"))
}

pub fn manifest(
    schema: &Json,
    path: &str,
    snapshot: i64,
    rows: i64,
    bytes: i64,
) -> Result<Vec<u8>> {
    let shape = Schema::parse_str(MANIFEST).map_err(|error| avro(&error))?;
    let mut writer = Writer::new(&shape, Vec::new());
    let schema = schema.to_string();
    for (name, value) in [
        ("schema", schema.as_str()),
        ("schema-id", "0"),
        ("partition-spec", "[]"),
        ("partition-spec-id", "0"),
        ("format-version", "2"),
        ("content", "data"),
    ] {
        writer
            .add_user_metadata(name.into(), value)
            .map_err(|error| avro(&error))?;
    }
    writer
        .append(record([
            ("status", Value::Int(1)),
            (
                "snapshot_id",
                Value::Union(1, Box::new(Value::Long(snapshot))),
            ),
            ("sequence_number", Value::Union(0, Box::new(Value::Null))),
            (
                "file_sequence_number",
                Value::Union(0, Box::new(Value::Null)),
            ),
            (
                "data_file",
                record([
                    ("content", Value::Int(0)),
                    ("file_path", Value::String(path.to_owned())),
                    ("file_format", Value::String("PARQUET".into())),
                    ("partition", Value::Record(vec![])),
                    ("record_count", Value::Long(rows)),
                    ("file_size_in_bytes", Value::Long(bytes)),
                ]),
            ),
        ]))
        .map_err(|error| avro(&error))?;
    writer.into_inner().map_err(|error| avro(&error))
}

pub fn manifest_list(
    old: Option<&[u8]>,
    path: &str,
    seq: i64,
    parent: i64,
    rows: i64,
    bytes: i64,
) -> Result<Vec<u8>> {
    let shape = Schema::parse_str(MANIFEST_LIST).map_err(|error| avro(&error))?;
    let mut writer = Writer::new(&shape, Vec::new());
    let seq_text = seq.to_string();
    let parent_text = if parent > 0 {
        parent.to_string()
    } else {
        "null".into()
    };
    for (name, value) in [
        ("format-version", "2"),
        ("snapshot-id", seq_text.as_str()),
        ("parent-snapshot-id", parent_text.as_str()),
        ("sequence-number", seq_text.as_str()),
    ] {
        writer
            .add_user_metadata(name.into(), value)
            .map_err(|error| avro(&error))?;
    }
    if let Some(old) = old {
        for entry in Reader::new(old).map_err(|error| avro(&error))? {
            writer
                .append(entry.map_err(|error| avro(&error))?)
                .map_err(|error| avro(&error))?;
        }
    }
    writer
        .append(record([
            ("manifest_path", Value::String(path.to_owned())),
            ("manifest_length", Value::Long(bytes)),
            ("partition_spec_id", Value::Int(0)),
            ("content", Value::Int(0)),
            ("sequence_number", Value::Long(seq)),
            ("min_sequence_number", Value::Long(seq)),
            ("added_snapshot_id", Value::Long(seq)),
            ("added_files_count", Value::Int(1)),
            ("existing_files_count", Value::Int(0)),
            ("deleted_files_count", Value::Int(0)),
            ("added_rows_count", Value::Long(rows)),
            ("existing_rows_count", Value::Long(0)),
            ("deleted_rows_count", Value::Long(0)),
        ]))
        .map_err(|error| avro(&error))?;
    writer.into_inner().map_err(|error| avro(&error))
}
