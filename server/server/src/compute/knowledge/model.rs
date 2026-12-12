//! Knowledge-base definitions and the records emitted by the sandbox job.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

pub const MAX_SOURCES: usize = 20;
pub const MAX_CHUNKS: usize = 100_000;

#[derive(Clone, Debug, Deserialize, Serialize, utoipa::ToSchema)]
#[schema(as = KnowledgeDefinition)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[serde(default)]
    pub description: String,
    pub sources: Vec<Source>,
    pub strategies: Vec<Strategy>,
    #[serde(default)]
    pub refresh: Refresh,
    /// The gateway endpoint (kind `embedding`) that makes the vectors of a hybrid strategy; none when there is no hybrid strategy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding: Option<String>,
}

impl Definition {
    /// The embedding endpoint a hybrid strategy needs, if there is one.
    #[must_use]
    pub fn embedding_endpoint(&self) -> Option<&str> {
        self.embedding.as_deref().filter(|_| self.has_hybrid())
    }

    #[must_use]
    pub fn has_hybrid(&self) -> bool {
        self.strategies
            .iter()
            .any(|s| matches!(s, Strategy::Hybrid { .. }))
    }

    /// The chat endpoints the graph strategies name.
    pub fn extractors(&self) -> impl Iterator<Item = &str> {
        self.strategies.iter().filter_map(|s| match s {
            Strategy::Graph { extractor } => Some(extractor.as_str()),
            _ => None,
        })
    }
}

/// A gateway endpoint's name: letters, digits, `_`, `-` and `.`, 64 at most (as the gateway makes them).
#[must_use]
pub fn valid_endpoint_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = KnowledgeSource)]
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

#[derive(Clone, Debug, Deserialize, Serialize, utoipa::ToSchema)]
#[schema(as = KnowledgeStrategy)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Strategy {
    Hybrid {
        #[serde(default)]
        chunk: Chunking,
    },
    Tree,
    /// Entities and relations a chat endpoint of the gateway reads out of each chunk.
    Graph {
        extractor: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize, utoipa::ToSchema)]
#[schema(as = KnowledgeChunking)]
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

/// When an index is made again: when a person asks (`manual`), or when the server finds that a source's files changed (`on_change`: a check
/// every 15 minutes, as the knowledge base's owner, at most twice an hour).
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = KnowledgeRefreshMode)]
#[serde(rename_all = "snake_case")]
pub enum RefreshMode {
    #[default]
    Manual,
    OnChange,
}

impl RefreshMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::OnChange => "on_change",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, utoipa::ToSchema)]
#[schema(as = KnowledgeRefresh)]
#[serde(deny_unknown_fields)]
pub struct Refresh {
    #[serde(default)]
    pub mode: RefreshMode,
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
    match (&definition.embedding, definition.has_hybrid()) {
        (Some(name), true) if valid_endpoint_name(name) => {}
        (None | Some(_), true) => {
            return Err("a hybrid strategy needs `embedding`: the name of a gateway endpoint of kind embedding".into());
        }
        (Some(_), false) => {
            return Err("`embedding` belongs with a hybrid strategy; this one has none".into());
        }
        (None, false) => {}
    }
    if definition
        .extractors()
        .any(|name| !valid_endpoint_name(name))
    {
        return Err(
            "a graph strategy needs `extractor`: the name of a gateway endpoint of kind chat"
                .into(),
        );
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
    /// A file the job did not read, and why (a plain reason, never a part of the file). The hash is of the file's bytes, so a change is seen.
    Skipped {
        source_id: String,
        source_kind: String,
        path: String,
        content_hash: String,
        reason: String,
    },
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

/// A file the index leaves out, kept with the run that left it out.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = UnindexedFile)]
pub struct LeftOut {
    pub source_id: String,
    pub path: String,
    pub content_hash: String,
    pub reason: String,
}

/// Does `name` match the shell-style pattern (`*` any run of characters, `?` one, `[abc]`, `[a-z]`, `[!abc]`)? As Python's `fnmatch.fnmatchcase`, which
/// the indexing job chooses its files with; `*` matches `/` too.
#[must_use]
pub fn fnmatch(name: &str, pattern: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    let (mut n, mut p) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        let step = match pattern.get(p) {
            Some('*') => {
                star = Some((p, n));
                p += 1;
                continue;
            }
            Some('?') => Some(1),
            Some('[') => match class_end(&pattern, p) {
                Some(end) => class_has(&pattern[p + 1..end], name[n]).then_some(end + 1 - p),
                // A `[` that is never closed is only itself.
                None => (name[n] == '[').then_some(1),
            },
            Some(&c) => (c == name[n]).then_some(1),
            None => None,
        };
        if let Some(width) = step {
            n += 1;
            p += width;
        } else if let Some((at, from)) = star {
            star = Some((at, from + 1));
            (p, n) = (at + 1, from + 1);
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// Where a `[...]` class that starts at `at` ends (the index of its `]`), if it does end: a `]` right after the `[` or `[!` is a member.
fn class_end(pattern: &[char], at: usize) -> Option<usize> {
    let mut i = at + 1;
    if pattern.get(i) == Some(&'!') {
        i += 1;
    }
    if pattern.get(i) == Some(&']') {
        i += 1;
    }
    pattern[i.min(pattern.len())..]
        .iter()
        .position(|c| *c == ']')
        .map(|offset| i + offset)
}

fn class_has(class: &[char], c: char) -> bool {
    let (negated, members) = match class.split_first() {
        Some(('!', rest)) => (true, rest),
        _ => (false, class),
    };
    let mut found = false;
    let mut i = 0;
    while i < members.len() {
        if i + 2 < members.len() && members[i + 1] == '-' {
            found |= members[i] <= c && c <= members[i + 2];
            i += 3;
        } else {
            found |= members[i] == c;
            i += 1;
        }
    }
    found != negated
}

/// A node or an edge of a knowledge base's graph, as a chat endpoint found it in one chunk.
#[derive(Debug)]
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

/// What a chat endpoint is told to do with each chunk of a graph strategy.
pub const EXTRACT_INSTRUCTION: &str = "You read one passage and write down its knowledge graph. Answer with one JSON object and nothing else: \
{\"entities\":[{\"name\":string,\"type\":string}],\"relations\":[{\"source\":string,\"relation\":string,\"target\":string}]}. \
Use names as the passage writes them, a short lower-case type such as person, place, organization, product, policy or date, and a short verb \
phrase as the relation. At most 12 entities and 12 relations; only what the passage says. If it says nothing of the kind, answer \
{\"entities\":[],\"relations\":[]}.";

const MAX_ENTITIES: usize = 12;
const MAX_RELATIONS: usize = 12;

/// The entities and relations a chat endpoint found in one chunk.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Extraction {
    /// `(name, type)`
    pub entities: Vec<(String, String)>,
    /// `(source name, relation, target name)`; both names are among the entities.
    pub relations: Vec<(String, String, String)>,
}

/// Reads an extractor's answer: a JSON object, perhaps in a code fence or after a sentence. Entities and relations are cut to a size, a relation
/// whose end is not named as an entity names it, and nothing empty is kept.
///
/// # Errors
/// The answer holds no JSON object of the asked shape.
pub fn parse_extraction(answer: &str) -> Result<Extraction, String> {
    let (start, end) = (answer.find('{'), answer.rfind('}'));
    let (Some(start), Some(end)) = (start, end) else {
        return Err("the answer holds no JSON object".into());
    };
    let value: serde_json::Value = serde_json::from_str(answer.get(start..=end).unwrap_or(""))
        .map_err(|_| "the answer is not JSON".to_string())?;
    let text = |v: &serde_json::Value, max: usize| {
        v.as_str()
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|s| !s.is_empty() && s.chars().count() <= max)
    };
    let entities = value["entities"]
        .as_array()
        .ok_or("the answer has no `entities` list")?;
    let relations = value["relations"]
        .as_array()
        .ok_or("the answer has no `relations` list")?;
    let mut found = Extraction::default();
    let have = |found: &mut Extraction, name: String, kind: String| {
        let key = name.to_lowercase();
        if !found.entities.iter().any(|(n, _)| n.to_lowercase() == key) {
            found.entities.push((name, kind));
        }
    };
    for entity in entities.iter().take(MAX_ENTITIES) {
        if let Some(name) = text(&entity["name"], 120) {
            let kind = text(&entity["type"], 40).unwrap_or_else(|| "entity".into());
            have(&mut found, name, kind.to_lowercase());
        }
    }
    for relation in relations.iter().take(MAX_RELATIONS) {
        if let (Some(src), Some(rel), Some(dst)) = (
            text(&relation["source"], 120),
            text(&relation["relation"], 80),
            text(&relation["target"], 120),
        ) {
            have(&mut found, src.clone(), "entity".into());
            have(&mut found, dst.clone(), "entity".into());
            let edge = (src, rel.to_lowercase(), dst);
            if !found.relations.contains(&edge) {
                found.relations.push(edge);
            }
        }
    }
    Ok(found)
}

/// The id of a graph node: the same name (in any case) is the same node everywhere in a knowledge base.
#[must_use]
pub fn node_id(name: &str) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    Sha256::digest(name.to_lowercase().as_bytes())
        .iter()
        .fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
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
            "embedding": "embed"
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
    fn models_are_named_where_a_strategy_needs_one() {
        let make = |strategies: serde_json::Value, embedding: serde_json::Value| -> Definition {
            serde_json::from_value(serde_json::json!({
                "sources": [{"kind":"volume","path":"docs.main.files","globs":["**/*.md"]}],
                "strategies": strategies,
                "embedding": embedding
            }))
            .unwrap()
        };
        let hybrid = serde_json::json!([{"kind":"hybrid"}]);
        let null = serde_json::Value::Null;
        assert!(validate(&make(hybrid.clone(), "embed".into())).is_ok());
        assert!(validate(&make(hybrid, null.clone())).is_err());
        assert!(validate(&make(serde_json::json!([{"kind":"tree"}]), "embed".into())).is_err());
        assert!(validate(&make(serde_json::json!([{"kind":"tree"}]), null.clone())).is_ok());
        let graph = serde_json::json!([{"kind":"graph","extractor":"chat"}]);
        assert!(validate(&make(graph, null.clone())).is_ok());
        assert!(
            serde_json::from_value::<Definition>(serde_json::json!({
                "sources": [], "strategies": [{"kind":"graph"}]
            }))
            .is_err(),
            "a graph strategy without an extractor is not a definition"
        );
        assert!(!valid_endpoint_name("a/b"));
    }

    #[test]
    fn an_extractors_answer_is_read_and_cut_to_size() {
        let answer = "Here you go:\n```json\n{\"entities\":[{\"name\":\"Ana\",\"type\":\"Person\"},{\"name\":\" \",\"type\":\"x\"}],\
            \"relations\":[{\"source\":\"Ana\",\"relation\":\"Leads\",\"target\":\"Atlas\"},{\"source\":\"\",\"relation\":\"x\",\"target\":\"y\"}]}\n```";
        let found = parse_extraction(answer).unwrap();
        assert_eq!(
            found.entities,
            vec![
                ("Ana".into(), "person".into()),
                ("Atlas".into(), "entity".into())
            ]
        );
        assert_eq!(
            found.relations,
            vec![("Ana".into(), "leads".into(), "Atlas".into())]
        );
        assert_eq!(node_id("ATLAS"), node_id("atlas"));
        assert!(parse_extraction("no json here").is_err());
        assert!(parse_extraction("{\"entities\":[]}").is_err());
        assert_eq!(
            parse_extraction("{\"entities\":[],\"relations\":[]}").unwrap(),
            Extraction::default()
        );
    }

    #[test]
    fn globs_choose_files_as_pythons_fnmatch_does() {
        for (name, pattern, expected) in [
            ("a/b.md", "**/*.md", true),
            ("b.md", "**/*.md", false),
            ("b.md", "*.md", true),
            ("a/b/c.md", "*.md", true),
            ("a/b.markdown", "*.md", false),
            ("a.pdf", "*.[pP][dD][fF]", true),
            ("a.txt", "*.[!t]xt", false),
            ("a.dxt", "*.[!t]xt", true),
            ("x1.md", "x?.md", true),
            ("x12.md", "x?.md", false),
            ("a]b", "a[]]b", true),
            ("a-b", "a[a-c-]b", true),
            ("anything", "*", true),
            ("", "*", true),
            ("ab", "a[b", false),
            ("a[b", "a[b", true),
        ] {
            assert_eq!(fnmatch(name, pattern), expected, "{name} against {pattern}");
        }
    }

    #[test]
    fn refresh_is_manual_or_on_change() {
        let make = |refresh: serde_json::Value| {
            serde_json::from_value::<Definition>(serde_json::json!({
                "sources": [{"kind":"volume","path":"docs.main.files","globs":["*.md"]}],
                "strategies": [{"kind":"tree"}], "refresh": refresh
            }))
        };
        assert_eq!(
            make(serde_json::json!({"mode": "on_change"}))
                .unwrap()
                .refresh
                .mode,
            RefreshMode::OnChange
        );
        assert_eq!(
            make(serde_json::json!({})).unwrap().refresh.mode,
            RefreshMode::Manual
        );
        assert!(make(serde_json::json!({"mode": "hourly"})).is_err());
    }

    #[test]
    fn rejects_chunk_overlap_and_duplicate_sources() {
        let mut definition: Definition = serde_json::from_value(serde_json::json!({
            "sources": [
                {"kind":"volume","path":"docs.main.files","globs":["**/*.md"]},
                {"kind":"volume","path":"docs.main.files","globs":["**/*.txt"]}
            ],
            "strategies": [{"kind":"hybrid","chunk":{"size":100,"overlap":100}}],
            "embedding": "embed"
        }))
        .unwrap();
        assert!(validate(&definition).is_err());
        definition.sources.pop();
        assert!(validate(&definition).is_err());
    }
}
