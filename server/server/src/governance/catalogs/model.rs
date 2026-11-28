//! What a catalog entry is, and the rules for a good one. Pure.

use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Catalog,
    Schema,
    Table,
    Volume,
    View,
    /// An `MLflow` experiment, a registered model, a prompt and a function (proposal 0008): named like a table, granted like one, and
    /// dropped and erased with the same durable tasks. What they hold is kept by the AI gateway, not as files of their own here.
    Experiment,
    Model,
    Prompt,
    Skill,
    McpServer,
    Function,
    /// Several steps with dependencies, run by Airflow (proposal 0014); named and granted like a table.
    Pipeline,
    Endpoint,
    KnowledgeBase,
    /// Features computed from a table, for training (point in time) and serving (an online store); proposal 0017.
    FeatureView,
}

impl Kind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Catalog => "catalog",
            Self::Schema => "schema",
            Self::Table => "table",
            Self::Volume => "volume",
            Self::View => "view",
            Self::Experiment => "experiment",
            Self::Model => "model",
            Self::Prompt => "prompt",
            Self::Skill => "skill",
            Self::McpServer => "mcp_server",
            Self::Function => "function",
            Self::Pipeline => "pipeline",
            Self::Endpoint => "endpoint",
            Self::KnowledgeBase => "knowledge_base",
            Self::FeatureView => "feature_view",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "catalog" => Self::Catalog,
            "schema" => Self::Schema,
            "table" => Self::Table,
            "volume" => Self::Volume,
            "view" => Self::View,
            "experiment" => Self::Experiment,
            "model" => Self::Model,
            "prompt" => Self::Prompt,
            "skill" => Self::Skill,
            "mcp_server" => Self::McpServer,
            "function" => Self::Function,
            "pipeline" => Self::Pipeline,
            "endpoint" => Self::Endpoint,
            "knowledge_base" => Self::KnowledgeBase,
            "feature_view" => Self::FeatureView,
            _ => return None,
        })
    }

    /// Whether it holds files of its own: a volume (any files) or a table (its Iceberg metadata and data files).
    #[must_use]
    pub fn holds_files(self) -> bool {
        matches!(self, Self::Volume | Self::Table)
    }

    /// What this must sit inside. A catalog sits at the tenant's root, which is no entry at all.
    #[must_use]
    pub fn parent(self) -> Option<Kind> {
        match self {
            Self::Catalog => None,
            Self::Schema => Some(Self::Catalog),
            Self::Table
            | Self::Volume
            | Self::View
            | Self::Experiment
            | Self::Model
            | Self::Prompt
            | Self::Skill
            | Self::McpServer
            | Self::Function
            | Self::Pipeline
            | Self::Endpoint
            | Self::KnowledgeBase
            | Self::FeatureView => Some(Self::Schema),
        }
    }
}

pub const CLASSIFICATIONS: [&str; 3] = ["normal", "personal", "sealed"];
/// Where bytes may live. Only the server's own storage exists today; others are refused, not quietly replaced.
pub const PLACEMENTS: [&str; 1] = ["local"];
pub const CONSISTENCIES: [&str; 2] = ["transaction", "snapshot"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Securable {
    pub id: String,
    pub org_id: String,
    /// The workspace its catalog belongs to: a catalog has exactly one, and everything inside it carries the same.
    pub workspace_id: String,
    /// Where its bytes are. A table or volume: its own folder in the store. A catalog: the root its objects' folders go under. A
    /// schema: its catalog's root. A view has none.
    pub folder: String,
    pub kind: Kind,
    pub parent_id: String,
    pub name: String,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub owner: String,
    pub classification: String,
    pub placement: String,
    pub consistency: String,
    /// `active`, or `dropping` while the drop task is still running.
    pub state: String,
    pub created_ms: i64,
    /// A table's current Iceberg metadata file, a path inside its folder. Empty for everything else.
    pub metadata: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metadata {
    pub description: Option<String>,
    pub tags: Vec<String>,
}

/// What a caller asks for. Empty choices get the defaults.
#[derive(Clone, Debug)]
pub struct Draft {
    pub kind: Kind,
    pub parent_id: String,
    pub name: String,
    pub classification: String,
    pub placement: String,
    pub consistency: String,
    /// A catalog only: the name of a registered storage location to keep its data in (none: the workspace's default storage).
    pub location: Option<String>,
    /// A table is born with its first Iceberg metadata file already written under this id: `(id, path of the file)`.
    pub table: Option<(String, String)>,
}

/// The folder of an object made under `root`: `<root>/<id>`.
#[must_use]
pub fn join_folder(root: &str, id: &str) -> String {
    format!("{root}/{id}")
}

/// Names are lower case words with digits and underscores, so they are safe in any URL, file name or SQL identifier.
#[must_use]
pub fn valid_name(n: &str) -> bool {
    let mut chars = n.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && n.len() <= 63
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Metadata is deliberately plain text so it is safe to show in the catalog.
pub fn check_metadata(description: &Option<String>, tags: &[String]) -> Result<(), String> {
    if description
        .as_ref()
        .is_some_and(|text| text.chars().count() > 2000)
    {
        return Err("description must be 2000 characters or fewer".into());
    }
    if tags.len() > 20 {
        return Err("there may be at most 20 tags".into());
    }
    let mut seen = HashSet::new();
    for tag in tags {
        if tag.is_empty()
            || tag.len() > 32
            || !tag
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        {
            return Err(
                "tags must be 1-32 lower case letters, digits, hyphens or underscores".into(),
            );
        }
        if !seen.insert(tag) {
            return Err("tags must be unique".into());
        }
    }
    Ok(())
}

/// Fills in defaults and refuses what cannot be honoured.
///
/// # Errors
/// A message saying what is wrong.
pub fn check(mut d: Draft) -> Result<Draft, String> {
    if !valid_name(&d.name) {
        return Err("name must be lower case letters, digits and underscores, starting with a letter (63 at most)".into());
    }
    if d.classification.is_empty() {
        d.classification = "normal".into();
    }
    if d.placement.is_empty() {
        d.placement = "local".into();
    }
    if d.consistency.is_empty() {
        d.consistency = if d.kind == Kind::Volume {
            "snapshot"
        } else {
            "transaction"
        }
        .into();
    }
    if !CLASSIFICATIONS.contains(&d.classification.as_str()) {
        return Err(format!(
            "classification must be one of {}",
            CLASSIFICATIONS.join(", ")
        ));
    }
    if !PLACEMENTS.contains(&d.placement.as_str()) {
        return Err(format!(
            "placement must be one of {}",
            PLACEMENTS.join(", ")
        ));
    }
    if !CONSISTENCIES.contains(&d.consistency.as_str()) {
        return Err(format!(
            "consistency must be one of {}",
            CONSISTENCIES.join(", ")
        ));
    }
    // A request this placement cannot keep is refused, never quietly weakened.
    if d.kind == Kind::Volume && d.consistency == "transaction" {
        return Err("a volume holds files and can only promise snapshot consistency".into());
    }
    if d.kind == Kind::Catalog && !d.parent_id.is_empty() {
        return Err("a catalog has no parent".into());
    }
    if d.kind != Kind::Catalog && d.parent_id.is_empty() {
        return Err("parent_id is required".into());
    }
    Ok(d)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn draft(kind: Kind) -> Draft {
        Draft {
            location: None,
            kind,
            parent_id: if kind == Kind::Catalog {
                String::new()
            } else {
                "p".into()
            },
            name: "sales".into(),
            classification: String::new(),
            placement: String::new(),
            consistency: String::new(),
            table: None,
        }
    }

    #[test]
    fn defaults_are_filled_and_follow_the_kind() {
        let t = check(draft(Kind::Table)).unwrap();
        assert_eq!(
            (
                t.classification.as_str(),
                t.placement.as_str(),
                t.consistency.as_str()
            ),
            ("normal", "local", "transaction")
        );
        assert_eq!(check(draft(Kind::Volume)).unwrap().consistency, "snapshot");
    }

    #[test]
    fn a_request_the_storage_cannot_keep_is_refused() {
        let mut v = draft(Kind::Volume);
        v.consistency = "transaction".into();
        assert!(check(v).is_err());
        let mut t = draft(Kind::Table);
        t.placement = "s3".into();
        assert!(check(t).is_err());
    }

    #[test]
    fn names_are_plain_words() {
        for bad in [
            "",
            "Sales",
            "1a",
            "a-b",
            "a b",
            "../x",
            "a/b",
            &"a".repeat(64),
        ] {
            assert!(!valid_name(bad), "{bad}");
        }
        assert!(valid_name("sales_2026"));
    }

    #[test]
    fn parents_follow_the_hierarchy() {
        assert_eq!(Kind::Volume.parent(), Some(Kind::Schema));
        assert_eq!(Kind::Schema.parent(), Some(Kind::Catalog));
        assert_eq!(Kind::Catalog.parent(), None);
        let mut c = draft(Kind::Catalog);
        c.parent_id = "x".into();
        assert!(check(c).is_err());
        let mut s = draft(Kind::Schema);
        s.parent_id.clear();
        assert!(check(s).is_err());
    }
}
