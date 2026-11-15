//! Knowledge-base definitions and the records emitted by the sandbox job.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

pub const VECTOR_SIZE: usize = 64;
pub const MAX_SOURCES: usize = 20;
pub const MAX_CHUNKS: usize = 100_000;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[serde(default)]
    pub description: String,
    pub sources: Vec<Source>,
    pub strategies: Vec<Strategy>,
    #[serde(default)]
    pub refresh: Refresh,
    #[serde(default = "gateway_embedding")]
    pub embedding: String,
}

fn gateway_embedding() -> String {
    "gateway".into()
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Source {
    Volume {
        path: String,
        #[serde(default)]
        globs: Vec<String>,
    },
    Table {
        path: String,
        text_column: String,
        id_column: String,
    },
}

impl Source {
    #[must_use]
    pub fn path(&self) -> &str {
        match self {
            Self::Volume { path, .. } | Self::Table { path, .. } => path,
        }
    }

    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Volume { .. } => "volume",
            Self::Table { .. } => "table",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Strategy {
    Hybrid {
        #[serde(default)]
        chunk: Chunking,
    },
    Tree,
    Graph,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Chunking {
    #[serde(default = "default_chunk_size")]
    pub size: usize,
    #[serde(default = "default_chunk_overlap")]
    pub overlap: usize,
}

impl Default for Chunking {
    fn default() -> Self {
        Self {
            size: default_chunk_size(),
            overlap: default_chunk_overlap(),
        }
    }
}

const fn default_chunk_size() -> usize {
    800
}

const fn default_chunk_overlap() -> usize {
    100
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Refresh {
    #[serde(default = "manual")]
    pub mode: String,
}

fn manual() -> String {
    "manual".into()
}

impl Default for Refresh {
    fn default() -> Self {
        Self { mode: manual() }
    }
}

pub fn validate(definition: &Definition) -> Result<(), String> {
    if definition.description.chars().count() > 2000 {
        return Err("description must be 2000 characters or fewer".into());
    }
    if definition.sources.is_empty() || definition.sources.len() > MAX_SOURCES {
        return Err(format!("a knowledge base needs 1 to {MAX_SOURCES} sources"));
    }
    if definition.strategies.is_empty() {
        return Err("a knowledge base needs at least one strategy".into());
    }
    if !matches!(definition.embedding.as_str(), "fake" | "gateway") {
        return Err("embedding must be fake or gateway".into());
    }
    if definition.refresh.mode != "manual" {
        return Err("refresh mode must be manual".into());
    }
    let mut source_paths = HashSet::new();
    for source in &definition.sources {
        if !valid_source_path(source.path()) || !source_paths.insert(source.path()) {
            return Err("source paths must be valid and unique".into());
        }
        match source {
            Source::Volume { globs, .. } => {
                if globs.is_empty()
                    || globs.len() > 32
                    || globs.iter().any(|glob| !valid_glob(glob))
                {
                    return Err("volume sources need 1 to 32 safe file globs".into());
                }
            }
            Source::Table {
                path,
                text_column,
                id_column,
            } => {
                if object_path(path).is_none_or(|(_, _, _, folder)| !folder.is_empty()) {
                    return Err("a table source path must name a table".into());
                }
                if !valid_column(text_column) || !valid_column(id_column) {
                    return Err("table source columns must be plain SQL identifiers".into());
                }
            }
        }
    }
    for strategy in &definition.strategies {
        if let Strategy::Hybrid { chunk } = strategy
            && (chunk.size == 0
                || chunk.size > 8000
                || chunk.overlap >= chunk.size
                || chunk.overlap > 2000)
        {
            return Err("chunk size must be 1 to 8000 and overlap must be smaller".into());
        }
    }
    Ok(())
}

pub fn object_path(path: &str) -> Option<(&str, &str, &str, &str)> {
    let (object, folder) = path.split_once('/').unwrap_or((path, ""));
    let mut parts = object.split('.');
    let catalog = parts.next()?;
    let schema = parts.next()?;
    let name = parts.next()?;
    if parts.next().is_some()
        || ![catalog, schema, name]
            .into_iter()
            .all(crate::governance::catalogs::model::valid_name)
        || !valid_relative(folder)
    {
        return None;
    }
    Some((catalog, schema, name, folder))
}

fn valid_source_path(path: &str) -> bool {
    object_path(path).is_some()
}

fn valid_relative(path: &str) -> bool {
    path.len() <= 512
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| part.is_empty() || (part != "." && part != ".."))
}

fn valid_glob(glob: &str) -> bool {
    !glob.is_empty()
        && glob.len() <= 256
        && !glob.starts_with('/')
        && !glob.contains('\\')
        && !glob.chars().any(char::is_control)
        && !glob.split('/').any(|part| part == "." || part == "..")
}

fn valid_column(column: &str) -> bool {
    let mut chars = column.chars();
    chars
        .next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && column.len() <= 63
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum OutputRecord {
    Document {
        source_id: String,
        source_kind: String,
        path: String,
        content_hash: String,
    },
    Chunk {
        source_id: String,
        source_kind: String,
        path: String,
        chunk_id: String,
        section: String,
        title: String,
        text: String,
        tokens: Vec<String>,
        content_hash: String,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineRecord {
    pub source_id: String,
    pub path: String,
    pub node_id: String,
    pub parent_id: String,
    pub title: String,
    pub level: usize,
    pub text: String,
    pub content_hash: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum GraphRecord {
    Node {
        source_id: String,
        path: String,
        chunk_id: String,
        node_id: String,
        kind: String,
        name: String,
    },
    Edge {
        source_id: String,
        path: String,
        chunk_id: String,
        src: String,
        rel: String,
        dst: String,
    },
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_and_invalid_columns() {
        let mut definition: Definition = serde_json::from_value(serde_json::json!({
            "sources": [{"kind":"volume","path":"docs.main.files/../private","globs":["**/*.md"]}],
            "strategies": [{"kind":"hybrid"}],
            "embedding": "fake"
        }))
        .unwrap();
        assert!(validate(&definition).is_err());
        definition.sources = vec![Source::Table {
            path: "docs.main.notes".into(),
            text_column: "body; drop table notes".into(),
            id_column: "id".into(),
        }];
        assert!(validate(&definition).is_err());
    }

    #[test]
    fn rejects_chunk_overlap_and_duplicate_sources() {
        let mut definition: Definition = serde_json::from_value(serde_json::json!({
            "sources": [
                {"kind":"volume","path":"docs.main.files","globs":["**/*.md"]},
                {"kind":"volume","path":"docs.main.files","globs":["**/*.txt"]}
            ],
            "strategies": [{"kind":"hybrid","chunk":{"size":100,"overlap":100}}],
            "embedding": "fake"
        }))
        .unwrap();
        assert!(validate(&definition).is_err());
        definition.sources.pop();
        assert!(validate(&definition).is_err());
    }
}
