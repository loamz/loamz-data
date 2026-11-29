//! A feature view's definition and the pure rules around it: what a definition may say, how a person's entity values become the key
//! the online store is read by, and how a stored row becomes an answer. Nothing here touches a database or the network.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::governance::catalogs::model::valid_name;

/// The most entities, features and keys one request may name.
pub const MAX_ENTITIES: usize = 4;
pub const MAX_FEATURES: usize = 500;
pub const MAX_ONLINE_ENTITIES: usize = 500;
pub const MAX_ONLINE_VIEWS: usize = 8;
pub const MAX_HISTORICAL_VIEWS: usize = 8;

/// The kinds of value an entity key may be.
pub const KEY_TYPES: [&str; 3] = ["int32", "int64", "string"];
/// The kinds of value a feature may be.
pub const FEATURE_TYPES: [&str; 6] = ["int32", "int64", "float32", "float64", "string", "bool"];

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = FeatureEntity)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    /// What the entity is called (Feast's entity name).
    pub name: String,
    /// The column of the source table that identifies it, which is also how a caller names it when asking for values.
    pub key: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, utoipa::ToSchema)]
#[schema(as = FeatureColumn)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    /// A column of the source table.
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub description: String,
}

/// What a person writes: data only. It is never a program and never a Feast file; the server writes the job that builds Feast's objects
/// from it, and the job runs in a sandbox.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, utoipa::ToSchema)]
#[schema(as = FeatureDefinition)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub entities: Vec<Entity>,
    /// `catalog.schema.table`.
    pub source: String,
    /// The column that says when each row's values were true.
    pub timestamp: String,
    pub features: Vec<Feature>,
    #[serde(default)]
    pub ttl_hours: Option<i64>,
    #[serde(default)]
    pub online: bool,
    /// The workspace connection (a `PostgreSQL` database the customer owns) that holds the online values. Needed when `online`.
    #[serde(default)]
    pub connection: Option<String>,
}

/// A column name as the job will quote it: letters, digits and underscores, so it can be nothing else.
#[must_use]
pub fn valid_column(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.len() <= 63
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The three parts of `catalog.schema.table`, if it is one.
#[must_use]
pub fn parts(name: &str) -> Option<[String; 3]> {
    let parts: Vec<&str> = name.split('.').collect();
    if parts.len() == 3 && parts.iter().all(|p| valid_name(p)) {
        Some([
            parts[0].to_owned(),
            parts[1].to_owned(),
            parts[2].to_owned(),
        ])
    } else {
        None
    }
}

/// A message saying what is wrong with a definition.
///
/// # Errors
/// What is wrong.
pub fn validate(def: &Definition) -> Result<(), String> {
    if def.entities.is_empty() || def.entities.len() > MAX_ENTITIES {
        return Err(format!("name between 1 and {MAX_ENTITIES} entities"));
    }
    let mut names = BTreeSet::new();
    let mut keys = BTreeSet::new();
    for e in &def.entities {
        if !valid_name(&e.name) || !valid_column(&e.key) {
            return Err(
                "an entity needs a name (lower case, digits, underscores) and a key column".into(),
            );
        }
        // Feast's own name for a training row's time in a point-in-time join.
        if e.key == "event_timestamp" {
            return Err("an entity key is not called event_timestamp".into());
        }
        if !KEY_TYPES.contains(&e.kind.as_str()) {
            return Err(format!(
                "an entity key is one of {}, not {:?}",
                KEY_TYPES.join(", "),
                e.kind
            ));
        }
        if !names.insert(e.name.as_str()) || !keys.insert(e.key.as_str()) {
            return Err("each entity has its own name and its own key column".into());
        }
    }
    if parts(&def.source).is_none() {
        return Err("the source is a table named catalog.schema.table".into());
    }
    if !valid_column(&def.timestamp) || keys.contains(def.timestamp.as_str()) {
        return Err("the timestamp is a column that is not an entity key".into());
    }
    if def.features.is_empty() || def.features.len() > MAX_FEATURES {
        return Err(format!("name between 1 and {MAX_FEATURES} features"));
    }
    let mut seen = BTreeSet::new();
    for f in &def.features {
        if !valid_column(&f.name) {
            return Err("a feature is named by a column of the source".into());
        }
        if !FEATURE_TYPES.contains(&f.kind.as_str()) {
            return Err(format!(
                "a feature is one of {}, not {:?}",
                FEATURE_TYPES.join(", "),
                f.kind
            ));
        }
        if f.description.chars().count() > 500 {
            return Err("a feature's description is 500 characters at most".into());
        }
        if keys.contains(f.name.as_str())
            || f.name == def.timestamp
            || !seen.insert(f.name.as_str())
        {
            return Err(
                "a feature is a column of its own: not a key, not the timestamp, not twice".into(),
            );
        }
    }
    if def.ttl_hours.is_some_and(|t| !(1..=87_600).contains(&t)) {
        return Err("ttl_hours is between 1 and 87600, or empty for no limit".into());
    }
    match (def.online, def.connection.as_deref()) {
        (true, Some(name)) if crate::compute::connections::model::valid_name(name) => {}
        (true, _) => {
            return Err("an online view names the connection that holds its values".into());
        }
        (false, Some(_)) => {
            return Err("a view that is not online has no connection".into());
        }
        (false, None) => {}
    }
    Ok(())
}

/// The key one row of the online store is found by: the entity values in the definition's order, as JSON with no spaces. The job writes
/// it the same way (`materialize_job.py`). Keys of the request that this view does not use are left to the caller to judge.
///
/// # Errors
/// A key is missing or not of its type.
pub fn entity_key(def: &Definition, wanted: &Map<String, Value>) -> Result<String, String> {
    let mut values = Vec::with_capacity(def.entities.len());
    for e in &def.entities {
        let v = wanted
            .get(&e.key)
            .ok_or_else(|| format!("{} is missing", e.key))?;
        let ok = match e.kind.as_str() {
            "int32" => v.as_i64().is_some_and(|n| i32::try_from(n).is_ok()),
            "int64" => v.as_i64().is_some(),
            _ => v.is_string(),
        };
        if !ok {
            return Err(format!("{} is not a {}", e.key, e.kind));
        }
        values.push(v.clone());
    }
    serde_json::to_string(&values).map_err(|_| "the key could not be written".to_owned())
}

/// Whether an Iceberg column type can hold a feature or key of the given type.
#[must_use]
pub fn column_fits(kind: &str, iceberg: &str) -> bool {
    match kind {
        "int32" => iceberg == "int",
        "int64" => matches!(iceberg, "int" | "long"),
        "float32" => iceberg == "float",
        "float64" => matches!(iceberg, "float" | "double"),
        "string" => iceberg == "string",
        "bool" => iceberg == "boolean",
        _ => false,
    }
}

/// Whether an Iceberg column type is a point in time.
#[must_use]
pub fn is_timestamp(iceberg: &str) -> bool {
    matches!(
        iceberg,
        "timestamp" | "timestamptz" | "timestamp_ns" | "timestamptz_ns"
    )
}

/// What the online store keeps of one entity: its values as the job wrote them, and when they were true.
#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    pub values: Map<String, Value>,
    /// Milliseconds since the epoch of the row's timestamp column.
    pub event_ms: i64,
}

/// One view's answer for one entity: every feature, or null for each when nothing is stored or the values are older than the ttl.
#[must_use]
pub fn answer(def: &Definition, stored: Option<&Stored>, now: i64) -> Map<String, Value> {
    let live = stored.filter(|s| {
        def.ttl_hours
            .is_none_or(|h| now.saturating_sub(s.event_ms) <= h.saturating_mul(3_600_000))
    });
    def.features
        .iter()
        .map(|f| {
            (
                f.name.clone(),
                live.and_then(|s| s.values.get(&f.name))
                    .cloned()
                    .unwrap_or(Value::Null),
            )
        })
        .collect()
}

/// Whether values materialized under `old` would be wrong under `new`: anything that says which values they are, or where they are kept.
/// A ttl or a description changes nothing that is stored.
#[must_use]
pub fn stored_values_change(old: &Definition, new: &Definition) -> bool {
    let columns = |d: &Definition| {
        d.features
            .iter()
            .map(|f| (f.name.clone(), f.kind.clone()))
            .collect::<Vec<_>>()
    };
    old.online
        && (!new.online
            || old.entities != new.entities
            || old.source != new.source
            || old.timestamp != new.timestamp
            || old.connection != new.connection
            || columns(old) != columns(new))
}

/// What a feature view says about itself to anyone who may select it: the definition without the connection's name.
#[must_use]
pub fn shown(def: &Definition, can_modify: bool) -> Definition {
    let mut result = def.clone();
    if !can_modify {
        result.connection = None;
    }
    result
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn def() -> Definition {
        serde_json::from_value(json!({
            "entities": [{"name": "user", "key": "user_id", "type": "int64"}],
            "source": "ml.fs.events", "timestamp": "event_ts",
            "features": [{"name": "clicks", "type": "int64"}, {"name": "score", "type": "float64", "description": "x"}],
            "ttl_hours": 24, "online": true, "connection": "features_pg"
        }))
        .unwrap()
    }

    #[test]
    fn a_good_definition_passes_and_bad_ones_say_why() {
        assert!(validate(&def()).is_ok());
        let mut d = def();
        d.features[0].name = "user_id".into();
        assert!(validate(&d).is_err());
        let mut d = def();
        d.timestamp = "bad name".into();
        assert!(validate(&d).is_err());
        let mut d = def();
        d.connection = None;
        assert!(validate(&d).is_err());
        let mut d = def();
        d.online = false;
        assert!(validate(&d).is_err());
        let mut d = def();
        d.source = "ml.events".into();
        assert!(validate(&d).is_err());
        let mut d = def();
        d.ttl_hours = Some(0);
        assert!(validate(&d).is_err());
        let mut d = def();
        d.features[1].kind = "decimal".into();
        assert!(validate(&d).is_err());
        assert!(serde_json::from_value::<Definition>(json!({"entities": [], "source": "a.b.c", "timestamp": "t", "features": [], "script": "x"})).is_err());
    }

    #[test]
    fn the_online_key_is_the_values_in_order_and_checks_types() {
        let d = def();
        let ask = |v: Value| entity_key(&d, v.as_object().unwrap());
        assert_eq!(ask(json!({"user_id": 12})).unwrap(), "[12]");
        assert!(ask(json!({"user_id": "12"})).is_err());
        assert!(ask(json!({"user_id": 1.5})).is_err());
        assert_eq!(ask(json!({"user_id": 12, "other": 1})).unwrap(), "[12]");
        assert!(ask(json!({"who": 12})).is_err());
        let mut two = def();
        two.entities.push(Entity {
            name: "shop".into(),
            key: "shop".into(),
            kind: "string".into(),
        });
        assert_eq!(
            entity_key(
                &two,
                json!({"shop": "é\"", "user_id": 3}).as_object().unwrap()
            )
            .unwrap(),
            "[3,\"é\\\"\"]"
        );
    }

    #[test]
    fn stored_values_are_dropped_only_when_they_would_be_wrong() {
        let old = def();
        let mut same = def();
        same.ttl_hours = None;
        same.features[0].description = "new words".into();
        assert!(!stored_values_change(&old, &same));
        for change in [
            |d: &mut Definition| d.source = "ml.fs.other".into(),
            |d: &mut Definition| d.timestamp = "at".into(),
            |d: &mut Definition| d.features.truncate(1),
            |d: &mut Definition| d.online = false,
        ] {
            let mut new = def();
            change(&mut new);
            assert!(stored_values_change(&old, &new));
        }
    }

    #[test]
    fn values_older_than_the_ttl_are_not_given() {
        let d = def();
        let stored = Stored {
            values: json!({"clicks": 4, "score": 0.5})
                .as_object()
                .unwrap()
                .clone(),
            event_ms: 1_000_000,
        };
        let fresh = answer(&d, Some(&stored), 1_000_000 + 3_600_000);
        assert_eq!(fresh["clicks"], 4);
        let stale = answer(&d, Some(&stored), 1_000_000 + 25 * 3_600_000);
        assert!(stale["clicks"].is_null() && stale["score"].is_null());
        assert!(answer(&d, None, 0)["clicks"].is_null());
    }
}
