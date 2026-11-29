//! The bounded, declarative part of a function definition.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, utoipa::ToSchema)]
#[schema(as = FunctionDefinition)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub language: Language,
    pub description: String,
    pub parameters: Vec<Parameter>,
    pub body: String,
    pub reads: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = FunctionLanguage)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Sql,
    Python,
}

#[derive(Clone, Debug, Deserialize, Serialize, utoipa::ToSchema)]
#[schema(as = FunctionParameter)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ParameterType,
    pub required: bool,
    pub description: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = FunctionParameterType)]
#[serde(rename_all = "lowercase")]
pub enum ParameterType {
    String,
    Integer,
    Number,
    Boolean,
}

/// Reject definitions outside the published limits before storing them or scheduling work.
pub fn validate(definition: &Definition) -> Result<(), &'static str> {
    if definition.description.len() > 500
        || definition.body.is_empty()
        || definition.body.len() > 16 * 1024
    {
        return Err("the function description or body is invalid");
    }
    if definition.parameters.len() > 16 || definition.reads.len() > 8 {
        return Err("the function has too many parameters or reads");
    }
    if definition.language == Language::Sql && !definition.reads.is_empty() {
        return Err("SQL reads are derived from the statement");
    }
    let mut names = HashSet::new();
    for parameter in &definition.parameters {
        if !crate::governance::catalogs::model::valid_name(&parameter.name)
            || parameter.description.len() > 500
            || !names.insert(&parameter.name)
        {
            return Err("a parameter name or description is invalid");
        }
    }
    let mut reads = HashSet::new();
    for name in &definition.reads {
        let parts = name.split('.').collect::<Vec<_>>();
        if parts.len() != 3
            || !parts
                .iter()
                .all(|p| crate::governance::catalogs::model::valid_name(p))
            || !reads.insert(name)
        {
            return Err("name each read as catalog.schema.volume");
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn definition() -> Definition {
        serde_json::from_value(json!({"language":"sql","description":"find", "parameters":[{"name":"name","type":"string","required":true,"description":"name"}],"body":"select :name", "reads":[]})).expect("definition")
    }

    #[test]
    fn bounds_and_declared_reads_are_checked() {
        let mut d = definition();
        assert!(validate(&d).is_ok());
        d.reads.push("one.two.three".into());
        assert!(validate(&d).is_err());
        d.language = Language::Python;
        assert!(validate(&d).is_ok());
        d.reads.push("one.two.three".into());
        assert!(validate(&d).is_err());
        d.reads.clear();
        d.parameters.push(d.parameters[0].clone());
        assert!(validate(&d).is_err());
        d.parameters.pop();
        d.body = "x".repeat(16 * 1024 + 1);
        assert!(validate(&d).is_err());
    }

    #[test]
    fn unknown_fields_and_types_are_rejected() {
        let mut value = serde_json::to_value(definition()).expect("json");
        value["extra"] = json!(true);
        assert!(serde_json::from_value::<Definition>(value).is_err());
        let mut value = serde_json::to_value(definition()).expect("json");
        value["parameters"][0]["type"] = json!("object");
        assert!(serde_json::from_value::<Definition>(value).is_err());
    }
}

/// Validate the complete argument object without converting or logging any value.
pub fn validate_arguments(
    definition: &Definition,
    arguments: &serde_json::Value,
) -> Result<(), &'static str> {
    let object = arguments.as_object().ok_or("arguments must be an object")?;
    let size = serde_json::to_vec(arguments)
        .map_err(|_| "arguments are invalid")?
        .len();
    if size > 64 * 1024 {
        return Err("arguments are too large");
    }
    for name in object.keys() {
        if !definition.parameters.iter().any(|p| p.name == *name) {
            return Err("an argument is not declared");
        }
    }
    for parameter in &definition.parameters {
        let Some(value) = object.get(&parameter.name) else {
            if parameter.required {
                return Err("a required argument is missing");
            }
            continue;
        };
        let valid = match parameter.kind {
            ParameterType::String => value.is_string(),
            ParameterType::Integer => value.as_i64().is_some(),
            ParameterType::Number => value.is_number(),
            ParameterType::Boolean => value.is_boolean(),
        };
        if !valid {
            return Err("an argument has the wrong type");
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod argument_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_extra_missing_and_wrong_types() {
        let d: Definition = serde_json::from_value(json!({"language":"sql", "description":"", "body":"select :x", "reads":[], "parameters":[{"name":"x", "type":"integer", "required":true, "description":""}]})).expect("definition");
        assert!(validate_arguments(&d, &json!({"x": 2})).is_ok());
        assert!(validate_arguments(&d, &json!({})).is_err());
        assert!(validate_arguments(&d, &json!({"x": "2"})).is_err());
        assert!(validate_arguments(&d, &json!({"x": 2, "extra": 1})).is_err());
    }
}
