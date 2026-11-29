//! A pipeline's definition and the Airflow file written from it. Pure.
//!
//! The definition is data: steps with what each one runs, and which steps must finish first. The file written for Airflow holds only the
//! structure (ids, order, retries, schedule); what a step runs stays here and is read when the step is dispatched, so nothing a person types
//! ever reaches Airflow's own parser.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

pub const MAX_STEPS: usize = 50;
pub const MAX_EDGES: usize = 200;
pub const MAX_SQL: usize = 16 * 1024;
pub const MAX_RETRIES: u8 = 5;
pub const MAX_PARAMS: usize = 20;
pub const MAX_ACTIVE_RUNS: u8 = 16;
pub const MAX_TEXT_PARAM: usize = 1000;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = PipelineDefinition)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[serde(default)]
    pub description: String,
    /// A cron expression of five fields, or none to run only when asked.
    #[serde(default)]
    pub schedule: Option<String>,
    /// Optional notification configuration (webhook or email) when a pipeline run fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notify: Option<crate::work::alerts::model::NotifyConfig>,
    /// Optional webhook secret reference when a pipeline run fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webhook_ref: Option<String>,
    /// How many runs of this pipeline may go at the same time (default 1, at most 16); more wait their turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_active_runs: Option<u8>,
    /// Values a run may be given; a SQL step names one as `${name}`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Param>,
    /// Short labels people group and filter pipelines by (`prod`, `team:sales`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub steps: Vec<Step>,
}

const MAX_TAGS: usize = 10;

/// A tag is short and plain: lower case letters, digits, and `-`, `_`, `.`, `:`.
fn valid_tag(tag: &str) -> bool {
    (1..=40).contains(&tag.len())
        && tag
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.:".contains(&b))
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = PipelineParameterType)]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    String,
    Number,
    Boolean,
    Date,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = PipelineParameter)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: ParamType,
    /// Used when a run is not given the value; without one the value is required.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// A value is checked against its type: text of 1000 characters at most without control characters, a finite number, a true or false, or a day as
/// `YYYY-MM-DD` that exists.
fn check_value(kind: ParamType, value: &serde_json::Value) -> Result<(), String> {
    use serde_json::Value;
    match (kind, value) {
        (ParamType::String, Value::String(text)) => {
            if text.chars().count() > MAX_TEXT_PARAM || text.chars().any(char::is_control) {
                return Err(format!(
                    "text of at most {MAX_TEXT_PARAM} characters, with no control characters"
                ));
            }
            Ok(())
        }
        (ParamType::Number, Value::Number(n)) if n.as_f64().is_some_and(f64::is_finite) => Ok(()),
        (ParamType::Boolean, Value::Bool(_)) => Ok(()),
        (ParamType::Date, Value::String(day)) => valid_day(day)
            .then_some(())
            .ok_or_else(|| "a day written YYYY-MM-DD".to_owned()),
        (ParamType::String, _) => Err("text".into()),
        (ParamType::Number, _) => Err("a number".into()),
        (ParamType::Boolean, _) => Err("true or false".into()),
        (ParamType::Date, _) => Err("a day written YYYY-MM-DD".into()),
    }
}

fn valid_day(day: &str) -> bool {
    let b = day.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let num = |r: std::ops::Range<usize>| day[r].parse::<u32>().ok();
    let (Some(y), Some(m), Some(d)) = (num(0..4), num(5..7), num(8..10)) else {
        return false;
    };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&d) && y >= 1
}

/// The values a run goes with: what it was given (checked against each type) and the defaults for the rest.
///
/// # Errors
/// A value the pipeline does not declare, of the wrong type, or missing without a default; the message says which.
pub fn resolve_params(
    definition: &Definition,
    given: &serde_json::Map<String, serde_json::Value>,
) -> Result<BTreeMap<String, serde_json::Value>, String> {
    if let Some(unknown) = given
        .keys()
        .find(|k| !definition.params.iter().any(|p| &p.name == *k))
    {
        return Err(format!("this pipeline has no parameter {unknown}"));
    }
    let mut values = BTreeMap::new();
    for param in &definition.params {
        let value = given
            .get(&param.name)
            .or(param.default.as_ref())
            .ok_or_else(|| format!("parameter {} needs a value", param.name))?;
        check_value(param.kind, value)
            .map_err(|want| format!("parameter {} must be {want}", param.name))?;
        values.insert(param.name.clone(), value.clone());
    }
    Ok(values)
}

/// A value as the SQL literal of its type: text between quotes with quotes doubled, a number as it is, true or false, a day as a `DATE`. Nothing
/// a person gives is ever text of the statement itself.
#[must_use]
pub fn sql_literal(kind: ParamType, value: &serde_json::Value) -> String {
    use serde_json::Value;
    match (kind, value) {
        (ParamType::String, Value::String(text)) => format!("'{}'", text.replace('\'', "''")),
        (ParamType::Date, Value::String(day)) => format!("DATE '{day}'"),
        (_, other) => other.to_string(),
    }
}

/// Every `${name}` in `sql`, in order. A `${` that does not close or names something that is not a parameter name is an error.
fn placeholders(sql: &str) -> Result<Vec<&str>, String> {
    let mut found = Vec::new();
    let mut rest = sql;
    while let Some(at) = rest.find("${") {
        let after = &rest[at + 2..];
        let end = after
            .find('}')
            .ok_or_else(|| "a ${ is not closed".to_owned())?;
        let name = &after[..end];
        if !valid_param_name(name) {
            return Err(format!("${{{name}}} is not a parameter name"));
        }
        found.push(name);
        rest = &after[end + 1..];
    }
    Ok(found)
}

/// The statement with each `${name}` written as the literal of its value.
///
/// # Errors
/// A placeholder that names no declared parameter.
pub fn substitute(
    definition: &Definition,
    sql: &str,
    values: &BTreeMap<String, serde_json::Value>,
) -> Result<String, String> {
    let mut out = String::with_capacity(sql.len());
    let mut rest = sql;
    while let Some(at) = rest.find("${") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let end = after
            .find('}')
            .ok_or_else(|| "a ${ is not closed".to_owned())?;
        let name = &after[..end];
        let param = definition
            .params
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| format!("${{{name}}} names no parameter"))?;
        let value = values
            .get(name)
            .ok_or_else(|| format!("parameter {name} has no value"))?;
        out.push_str(&sql_literal(param.kind, value));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn valid_param_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.len() <= 40
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = PipelineStep)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    pub kind: StepKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub retries: u8,
    /// `sql`: the statement. `job`: nothing. `import`: nothing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sql: String,
    /// `job`: the Python file to run, `catalog.schema.volume/path/to/file.py`. `import`: the file to read, the same way.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// `job`: the volume that keeps what it leaves, `catalog.schema.volume`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output: String,
    /// `import`: the table to make or add to, `catalog.schema.table`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    /// `import`: `create` (default), `append` or `replace`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    /// `check`: condition expected on the result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
    /// `check`: whether to fail or warn if the condition does not hold (default: fail).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_fail: Option<OnFail>,
    /// `ingest_files`: volume name or id, folder and file format.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub volume: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_files: Option<usize>,
    /// `maintenance`: table name or id, action and optional retention in seconds.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub table: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older_than: Option<i64>,
    /// `job`: tables and volumes to read (`catalog.schema.name`), tables it may write, and its time limit in seconds (default 3600).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub table_writes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_s: Option<i64>,
    /// `job`: names of secrets and connections and an optional JSON arguments object.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<serde_json::Map<String, serde_json::Value>>,
    /// `ingest`: external connection name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub connection: String,
    /// `ingest`: source table names (empty when `sql` holds a custom query).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<String>,
    /// `ingest`: key column for `merge` mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(n: &u8) -> bool {
    *n == 0
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = PipelineStepKind)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Sql,
    Job,
    Import,
    Ingest,
    IngestFiles,
    Maintenance,
    Check,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Default, utoipa::ToSchema)]
#[schema(as = PipelineOnFail)]
#[serde(rename_all = "lowercase")]
pub enum OnFail {
    #[default]
    Fail,
    Warn,
}

impl OnFail {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fail => "fail",
            Self::Warn => "warn",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = PipelineComparison)]
pub enum ExpectOp {
    #[serde(rename = "==", alias = "=")]
    Eq,
    #[serde(rename = "!=")]
    Neq,
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = ">=")]
    Gte,
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = "<=")]
    Lte,
    #[serde(rename = "rows_exist")]
    RowsExist,
    #[serde(rename = "no_rows")]
    NoRows,
}

impl ExpectOp {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Eq => "==",
            Self::Neq => "!=",
            Self::Gt => ">",
            Self::Gte => ">=",
            Self::Lt => "<",
            Self::Lte => "<=",
            Self::RowsExist => "rows_exist",
            Self::NoRows => "no_rows",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = PipelineExpectation)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    #[serde(default)]
    pub column: String,
    pub op: ExpectOp,
    #[serde(default)]
    pub value: serde_json::Value,
}

impl Expect {
    /// Evaluates this expectation against query result columns and rows.
    /// Returns `(passed, actual_value_representation)`.
    #[must_use]
    pub fn evaluate(&self, columns: &[String], rows: &[Vec<serde_json::Value>]) -> (bool, String) {
        match self.op {
            ExpectOp::NoRows => (rows.is_empty(), format!("{} rows", rows.len())),
            ExpectOp::RowsExist => (!rows.is_empty(), format!("{} rows", rows.len())),
            ExpectOp::Eq
            | ExpectOp::Neq
            | ExpectOp::Gt
            | ExpectOp::Gte
            | ExpectOp::Lt
            | ExpectOp::Lte => {
                if rows.is_empty() {
                    return (false, "no rows".to_owned());
                }
                let Some(col_idx) = columns
                    .iter()
                    .position(|c| c.eq_ignore_ascii_case(&self.column))
                else {
                    return (false, format!("column '{}' not found", self.column));
                };
                let cell = &rows[0].get(col_idx).unwrap_or(&serde_json::Value::Null);
                let actual_str = match cell {
                    serde_json::Value::Null => "null".to_owned(),
                    serde_json::Value::Bool(b) => b.to_string(),
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                let passed = match self.op {
                    ExpectOp::Eq => values_equal(cell, &self.value),
                    ExpectOp::Neq => !values_equal(cell, &self.value),
                    ExpectOp::Gt => compare_num(cell, &self.value).is_some_and(|cmp| cmp > 0),
                    ExpectOp::Gte => compare_num(cell, &self.value).is_some_and(|cmp| cmp >= 0),
                    ExpectOp::Lt => compare_num(cell, &self.value).is_some_and(|cmp| cmp < 0),
                    ExpectOp::Lte => compare_num(cell, &self.value).is_some_and(|cmp| cmp <= 0),
                    ExpectOp::NoRows | ExpectOp::RowsExist => unreachable!(),
                };
                (passed, actual_str)
            }
        }
    }
}

fn to_f64(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.parse::<f64>().ok(),
        _ => None,
    }
}

fn compare_num(a: &serde_json::Value, b: &serde_json::Value) -> Option<i8> {
    let (na, nb) = (to_f64(a)?, to_f64(b)?);
    if na < nb {
        Some(-1)
    } else if na > nb {
        Some(1)
    } else {
        Some(0)
    }
}

fn values_equal(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    if let (Some(na), Some(nb)) = (to_f64(a), to_f64(b)) {
        return (na - nb).abs() < f64::EPSILON;
    }
    match (a, b) {
        (serde_json::Value::Null, serde_json::Value::Null) => true,
        (serde_json::Value::Bool(x), serde_json::Value::Bool(y)) => x == y,
        (serde_json::Value::String(x), serde_json::Value::String(y)) => x == y,
        (serde_json::Value::String(x), other) | (other, serde_json::Value::String(x)) => {
            x == &other.to_string()
        }
        _ => a == b,
    }
}

fn valid_step_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && id.len() <= 40
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Five fields of digits and the characters of cron, so the value is safe to put in a file and Airflow reads it the same way.
fn valid_cron(cron: &str) -> bool {
    let fields: Vec<&str> = cron.split_whitespace().collect();
    fields.len() == 5
        && fields.iter().all(|f| {
            !f.is_empty()
                && f.len() <= 40
                && f.chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, '*' | '/' | ',' | '-'))
        })
}

/// `catalog.schema.name` where each part is a valid catalog name, and optionally `/path` after it.
pub fn split_file(value: &str) -> Option<(Vec<String>, String)> {
    let (object, path) = value.split_once('/')?;
    let parts = object.split('.').map(str::to_owned).collect::<Vec<_>>();
    let valid = parts.len() == 3
        && parts
            .iter()
            .all(|p| crate::governance::catalogs::model::valid_name(p));
    (valid
        && !path.is_empty()
        && path.len() <= 512
        && !path
            .split('/')
            .any(|p| p.is_empty() || p == ".." || p == "."))
    .then_some((parts, path.to_owned()))
}

pub fn split_object(value: &str) -> Option<Vec<String>> {
    let parts = value.split('.').map(str::to_owned).collect::<Vec<_>>();
    (parts.len() == 3
        && parts
            .iter()
            .all(|p| crate::governance::catalogs::model::valid_name(p)))
    .then_some(parts)
}

#[allow(clippy::too_many_lines)]
fn validate_step(step: &Step, ids: &HashSet<&str>) -> Result<(), String> {
    if !valid_step_id(&step.id) {
        return Err(format!(
            "step id {:?}: start with a letter, then lowercase letters, digits and _ (40 at most)",
            step.id
        ));
    }
    let mut seen = HashSet::new();
    for need in &step.needs {
        if !ids.contains(need.as_str()) || *need == step.id || !seen.insert(need) {
            return Err(format!(
                "step {} needs {need}, which is not another step of this pipeline (or is named twice)",
                step.id
            ));
        }
    }
    if step.retries > MAX_RETRIES {
        return Err(format!("a step retries at most {MAX_RETRIES} times"));
    }
    if step.kind != StepKind::Job
        && !(step.secrets.is_empty()
            && step.connections.is_empty()
            && step.arguments.is_none()
            && step.inputs.is_empty()
            && step.table_writes.is_empty()
            && step.timeout_s.is_none())
        || step.kind != StepKind::IngestFiles
            && !(step.volume.is_empty()
                && step.folder.is_empty()
                && step.format.is_empty()
                && step.max_files.is_none())
        || step.kind != StepKind::Maintenance
            && !(step.table.is_empty() && step.action.is_empty() && step.older_than.is_none())
    {
        return Err(format!(
            "step {} contains fields for another step kind",
            step.id
        ));
    }
    match step.kind {
        StepKind::Sql => {
            if step.sql.trim().is_empty() || step.sql.len() > MAX_SQL {
                return Err(format!(
                    "step {}: a SQL statement of 1 to {MAX_SQL} characters",
                    step.id
                ));
            }
            if !(step.file.is_empty()
                && step.output.is_empty()
                && step.target.is_empty()
                && step.expect.is_none()
                && step.on_fail.is_none())
            {
                return Err(format!("step {}: a SQL step has only a statement", step.id));
            }
        }
        StepKind::Job => {
            if step.secrets.len() > 8
                || step.connections.len() > 8
                || step.arguments.as_ref().is_some_and(|v| {
                    serde_json::to_vec(v).map_or(true, |bytes| bytes.len() > 65_536)
                })
            {
                return Err(format!(
                    "step {}: a job takes up to 8 secrets, 8 connections and 64 KiB of arguments",
                    step.id
                ));
            }
            if split_file(&step.file).is_none() || !step.file.to_ascii_lowercase().ends_with(".py")
            {
                return Err(format!(
                    "step {}: name the Python file as catalog.schema.volume/path.py",
                    step.id
                ));
            }
            if (step.output.is_empty() && step.table_writes.is_empty())
                || (!step.output.is_empty() && split_object(&step.output).is_none())
            {
                return Err(format!(
                    "step {}: name the output volume as catalog.schema.volume, or the tables it writes",
                    step.id
                ));
            }
            if step.inputs.len() > 8
                || step.table_writes.len() > 8
                || step
                    .inputs
                    .iter()
                    .chain(&step.table_writes)
                    .any(|name| split_object(name).is_none())
                || step.timeout_s.is_some_and(|t| !(1..=3600).contains(&t))
            {
                return Err(format!(
                    "step {}: a job takes up to 8 inputs and 8 written tables, named catalog.schema.name, and runs at most 3600 seconds",
                    step.id
                ));
            }
            if !(step.sql.is_empty()
                && step.target.is_empty()
                && step.expect.is_none()
                && step.on_fail.is_none())
            {
                return Err(format!(
                    "step {}: a job step has only a file and an output",
                    step.id
                ));
            }
        }
        StepKind::IngestFiles => {
            if step.volume.is_empty()
                || step.volume.len() > 160
                || !matches!(step.format.as_str(), "csv" | "parquet")
                || split_object(&step.target).is_none()
                || !(1..=10).contains(&step.max_files.unwrap_or(1))
                || step.folder.len() > 1024
                || step.folder.contains(['\\', '\0'])
                || (!step.folder.is_empty()
                    && step
                        .folder
                        .split('/')
                        .any(|part| matches!(part, "" | "." | "..")))
            {
                return Err(format!(
                    "step {}: ingest files needs a volume, a valid folder, csv or parquet, a target table and 1 to 10 files",
                    step.id
                ));
            }
        }
        StepKind::Maintenance => {
            if step.table.is_empty()
                || step.table.len() > 160
                || !matches!(step.action.as_str(), "compact" | "expire")
                || step
                    .older_than
                    .is_some_and(|n| step.action != "expire" || !(1..=31_536_000).contains(&n))
            {
                return Err(format!(
                    "step {}: maintenance needs a table and compact or expire; retention is seconds up to a year",
                    step.id
                ));
            }
        }
        StepKind::Import => {
            if split_file(&step.file).is_none() {
                return Err(format!(
                    "step {}: name the file as catalog.schema.volume/path",
                    step.id
                ));
            }
            if split_object(&step.target).is_none() {
                return Err(format!(
                    "step {}: name the table as catalog.schema.table",
                    step.id
                ));
            }
            if !matches!(step.mode.as_str(), "" | "create" | "append" | "replace") {
                return Err(format!(
                    "step {}: mode is create, append or replace",
                    step.id
                ));
            }
            if !(step.sql.is_empty()
                && step.output.is_empty()
                && step.expect.is_none()
                && step.on_fail.is_none())
            {
                return Err(format!(
                    "step {}: an import step has only a file and a table",
                    step.id
                ));
            }
        }
        StepKind::Check => {
            if step.sql.trim().is_empty() || step.sql.len() > MAX_SQL {
                return Err(format!(
                    "step {}: a SQL statement of 1 to {MAX_SQL} characters",
                    step.id
                ));
            }
            let Some(expect) = &step.expect else {
                return Err(format!(
                    "step {}: a check step requires an expect condition",
                    step.id
                ));
            };
            if !matches!(expect.op, ExpectOp::RowsExist | ExpectOp::NoRows) {
                if expect.column.trim().is_empty() || expect.column.len() > 128 {
                    return Err(format!(
                        "step {}: expect.column is required (up to 128 characters)",
                        step.id
                    ));
                }
                if matches!(
                    expect.op,
                    ExpectOp::Gt | ExpectOp::Gte | ExpectOp::Lt | ExpectOp::Lte
                ) && to_f64(&expect.value).is_none()
                {
                    return Err(format!(
                        "step {}: numeric comparison '{}' requires a numeric value",
                        step.id,
                        expect.op.as_str()
                    ));
                }
            }
            if !(step.file.is_empty() && step.output.is_empty() && step.target.is_empty()) {
                return Err(format!(
                    "step {}: a check step has only a statement and expect condition",
                    step.id
                ));
            }
        }
        StepKind::Ingest => {
            if step.connection.trim().is_empty() {
                return Err(format!(
                    "step {}: an ingest step requires a connection",
                    step.id
                ));
            }
            if split_object(&step.target).is_none() {
                return Err(format!(
                    "step {}: name the table as catalog.schema.table",
                    step.id
                ));
            }
            if step.tables.is_empty() && step.sql.trim().is_empty() {
                return Err(format!(
                    "step {}: an ingest step requires tables or a query",
                    step.id
                ));
            }
            if !matches!(
                step.mode.as_str(),
                "" | "create" | "replace" | "append" | "merge"
            ) {
                return Err(format!(
                    "step {}: mode is create, replace, append or merge",
                    step.id
                ));
            }
            if step.mode == "merge" && step.key.as_deref().is_none_or(|k| k.trim().is_empty()) {
                return Err(format!(
                    "step {}: merge mode requires a key column",
                    step.id
                ));
            }
        }
    }
    Ok(())
}

/// Rejects a definition outside the published limits, or one that cannot run, before it is stored.
///
/// # Errors
/// What is wrong, in a sentence.
pub fn validate(definition: &Definition) -> Result<(), String> {
    if definition.description.len() > 500 {
        return Err("the description is too long".into());
    }
    if definition.tags.len() > MAX_TAGS || !definition.tags.iter().all(|t| valid_tag(t)) {
        return Err(format!(
            "at most {MAX_TAGS} tags, each 1 to 40 of a-z, 0-9, - _ . :"
        ));
    }
    if definition
        .schedule
        .as_deref()
        .is_some_and(|s| !valid_cron(s))
    {
        return Err("the schedule must be a cron expression of five fields".into());
    }
    if definition.steps.is_empty() || definition.steps.len() > MAX_STEPS {
        return Err(format!("a pipeline has 1 to {MAX_STEPS} steps"));
    }
    let ids: HashSet<&str> = definition.steps.iter().map(|s| s.id.as_str()).collect();
    if ids.len() != definition.steps.len() {
        return Err("two steps have the same id".into());
    }
    let mut edges = 0;
    for step in &definition.steps {
        validate_step(step, &ids)?;
        edges += step.needs.len();
    }
    if edges > MAX_EDGES {
        return Err(format!("a pipeline has at most {MAX_EDGES} dependencies"));
    }
    if has_cycle(&definition.steps) {
        return Err("the steps depend on each other in a circle".into());
    }
    if definition
        .max_active_runs
        .is_some_and(|n| n == 0 || n > MAX_ACTIVE_RUNS)
    {
        return Err(format!("runs at the same time: 1 to {MAX_ACTIVE_RUNS}"));
    }
    validate_params(definition)?;
    if let Some(webhook_ref) = &definition.webhook_ref
        && webhook_ref.trim().is_empty()
    {
        return Err("webhook_ref must not be empty".into());
    }
    if let Some(notify) = &definition.notify {
        match notify {
            crate::work::alerts::model::NotifyConfig::Webhook { reference } => {
                if reference.trim().is_empty() {
                    return Err("webhook notification needs a secret reference".into());
                }
            }
            crate::work::alerts::model::NotifyConfig::Email { to } => {
                if to.is_empty() || to.iter().any(|e| e.trim().is_empty()) {
                    return Err("email notification needs at least one recipient address".into());
                }
            }
        }
    }
    Ok(())
}

fn validate_params(definition: &Definition) -> Result<(), String> {
    if definition.params.len() > MAX_PARAMS {
        return Err(format!("a pipeline has at most {MAX_PARAMS} parameters"));
    }
    let mut names = HashSet::new();
    for param in &definition.params {
        if !valid_param_name(&param.name) {
            return Err(format!(
                "parameter {:?}: letters, digits and _, starting with a letter (40 at most)",
                param.name
            ));
        }
        if !names.insert(param.name.as_str()) {
            return Err(format!("two parameters are named {}", param.name));
        }
        match &param.default {
            Some(default) => check_value(param.kind, default)
                .map_err(|want| format!("the default of {} must be {want}", param.name))?,
            // Nobody gives a scheduled run its values.
            None if definition.schedule.is_some() => {
                return Err(format!(
                    "parameter {} needs a default: a schedule starts runs with no values",
                    param.name
                ));
            }
            None => {}
        }
    }
    for step in &definition.steps {
        for name in placeholders(&step.sql).map_err(|e| format!("step {}: {e}", step.id))? {
            if !names.contains(name) {
                return Err(format!(
                    "step {} uses ${{{name}}}, which is not a parameter of this pipeline",
                    step.id
                ));
            }
        }
    }
    Ok(())
}

fn has_cycle(steps: &[Step]) -> bool {
    let mut waiting: HashMap<&str, usize> = steps
        .iter()
        .map(|s| (s.id.as_str(), s.needs.len()))
        .collect();
    let mut ready: Vec<&str> = waiting
        .iter()
        .filter(|(_, n)| **n == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut done = 0;
    while let Some(id) = ready.pop() {
        done += 1;
        for step in steps.iter().filter(|s| s.needs.iter().any(|n| n == id)) {
            if let Some(n) = waiting.get_mut(step.id.as_str()) {
                *n -= 1;
                if *n == 0 {
                    ready.push(step.id.as_str());
                }
            }
        }
    }
    done != steps.len()
}

/// The id Airflow knows a pipeline by: made here from the catalog id, never from anything a person typed.
#[must_use]
pub fn dag_id(securable_id: &str) -> String {
    format!("p_{}", securable_id.replace('-', ""))
}

/// The file Airflow reads (its YAML Dag format, Airflow 3.4). Only structure goes in: ids this server made, validated step ids and numbers,
/// and a cron of digits. A step is always the one operator `LoamzStep`, which asks this server what to run.
#[must_use]
pub fn airflow_file(securable_id: &str, definition: &Definition) -> String {
    let mut lines = vec![
        "$schema: https://airflow.apache.org/schemas/dag/2026-10-30.json".to_owned(),
        format!("dag_id: {}", dag_id(securable_id)),
        definition.schedule.as_ref().map_or_else(
            || "schedule: null".to_owned(),
            |cron| format!("schedule: \"{cron}\""),
        ),
        "start_date: 2026-01-01T00:00:00+00:00".to_owned(),
        "catchup: false".to_owned(),
        format!(
            "max_active_runs: {}",
            definition.max_active_runs.unwrap_or(1)
        ),
        "is_paused_upon_creation: false".to_owned(),
        "tasks:".to_owned(),
    ];
    for step in &definition.steps {
        lines.push(format!("  - id: {}", step.id));
        lines.push("    uses: loamz_airflow.operators.LoamzStep".to_owned());
        if !step.needs.is_empty() {
            lines.push(format!("    needs: [{}]", step.needs.join(", ")));
        }
        if step.retries > 0 {
            lines.push(format!("    retries: {}", step.retries));
        }
        lines.push("    with:".to_owned());
        lines.push(format!("      pipeline: \"{securable_id}\""));
        lines.push(format!("      step: \"{}\"", step.id));
    }
    lines.push(String::new());
    lines.join("\n")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn step(id: &str, needs: &[&str]) -> Step {
        Step {
            id: id.into(),
            kind: StepKind::Sql,
            needs: needs.iter().map(|n| (*n).into()).collect(),
            retries: 0,
            sql: "SELECT 1".into(),
            file: String::new(),
            output: String::new(),
            target: String::new(),
            mode: String::new(),
            expect: None,
            on_fail: None,
            volume: String::new(),
            folder: String::new(),
            format: String::new(),
            max_files: None,
            table: String::new(),
            action: String::new(),
            older_than: None,
            secrets: Vec::new(),
            connections: Vec::new(),
            arguments: None,
            inputs: Vec::new(),
            table_writes: Vec::new(),
            timeout_s: None,
            connection: String::new(),
            tables: Vec::new(),
            key: None,
        }
    }

    #[test]
    fn tags_are_short_and_plain() {
        for ok in ["prod", "team:sales", "v1.2_x-y"] {
            assert!(valid_tag(ok), "{ok}");
        }
        for bad in ["", "Prod", "a b", "<x>", &"a".repeat(41)] {
            assert!(!valid_tag(bad), "{bad}");
        }
    }

    fn pipeline(steps: Vec<Step>) -> Definition {
        Definition {
            description: String::new(),
            schedule: None,
            notify: None,
            webhook_ref: None,
            max_active_runs: None,
            params: Vec::new(),
            tags: Vec::new(),
            steps,
        }
    }

    #[test]
    fn a_good_pipeline_passes_and_a_bad_one_says_why() {
        assert!(validate(&pipeline(vec![step("a", &[]), step("b", &["a"])])).is_ok());
        assert!(validate(&pipeline(vec![])).is_err());
        assert!(
            validate(&pipeline(vec![step("a", &["b"]), step("b", &["a"])]))
                .unwrap_err()
                .contains("circle")
        );
        assert!(validate(&pipeline(vec![step("a", &["a"])])).is_err());
        assert!(validate(&pipeline(vec![step("a", &[]), step("a", &[])])).is_err());
        assert!(validate(&pipeline(vec![step("A", &[])])).is_err());
        assert!(validate(&pipeline(vec![step("a", &["ghost"])])).is_err());
    }

    #[test]
    fn schedule_and_limits_are_checked() {
        let mut d = pipeline(vec![step("a", &[])]);
        d.schedule = Some("0 2 * * *".into());
        assert!(validate(&d).is_ok());
        for bad in [
            "* * *",
            "0 2 * * * *",
            "$(x) * * * *",
            "0 2 * * mon",
            "a b c d e",
        ] {
            d.schedule = Some(bad.into());
            assert!(validate(&d).is_err(), "{bad}");
        }
        let many = (0..=MAX_STEPS)
            .map(|i| step(&format!("s{i}"), &[]))
            .collect();
        assert!(validate(&pipeline(many)).is_err());
        let mut retrying = step("a", &[]);
        retrying.retries = MAX_RETRIES + 1;
        assert!(validate(&pipeline(vec![retrying])).is_err());
    }

    #[test]
    fn each_kind_has_exactly_its_own_fields() {
        let mut job = step("j", &[]);
        job.kind = StepKind::Job;
        job.sql = String::new();
        job.file = "nyc.main.uploads/a/b.py".into();
        job.output = "nyc.main.results".into();
        assert!(validate(&pipeline(vec![job.clone()])).is_ok());
        job.file = "nyc.main.uploads/../b.py".into();
        assert!(validate(&pipeline(vec![job.clone()])).is_err());
        job.file = "nyc.main.uploads/b.sh".into();
        assert!(validate(&pipeline(vec![job])).is_err());
        let mut import = step("i", &[]);
        import.kind = StepKind::Import;
        import.sql = String::new();
        import.file = "nyc.main.uploads/orders.csv".into();
        import.target = "nyc.main.orders".into();
        assert!(validate(&pipeline(vec![import.clone()])).is_ok());
        import.mode = "upsert".into();
        assert!(validate(&pipeline(vec![import])).is_err());

        let mut check = step("c", &[]);
        check.kind = StepKind::Check;
        check.sql = "SELECT count(*) AS bad FROM c.s.t WHERE id IS NULL".into();
        check.expect = Some(Expect {
            column: "bad".into(),
            op: ExpectOp::Eq,
            value: serde_json::json!(0),
        });
        check.on_fail = Some(OnFail::Fail);
        assert!(validate(&pipeline(vec![check.clone()])).is_ok());

        // Check without expect is rejected
        let mut no_expect = check.clone();
        no_expect.expect = None;
        assert!(validate(&pipeline(vec![no_expect])).is_err());

        // Check with extra fields is rejected
        let mut bad_check = check.clone();
        bad_check.file = "some.file/path".into();
        assert!(validate(&pipeline(vec![bad_check])).is_err());

        // Numeric comparison without numeric value is rejected
        let mut non_num = check.clone();
        non_num.expect = Some(Expect {
            column: "bad".into(),
            op: ExpectOp::Gt,
            value: serde_json::json!("not_a_number"),
        });
        assert!(validate(&pipeline(vec![non_num])).is_err());

        // SQL step cannot have expect or on_fail
        let mut sql_with_expect = step("s", &[]);
        sql_with_expect.expect = check.expect.clone();
        assert!(validate(&pipeline(vec![sql_with_expect])).is_err());
    }

    #[test]
    fn expect_evaluate_handles_all_operations() {
        let cols = vec!["bad".to_owned(), "name".to_owned(), "score".to_owned()];
        let rows = vec![vec![
            serde_json::json!(0),
            serde_json::json!("alice"),
            serde_json::json!(95.5),
        ]];

        // Eq
        let eq_pass = Expect {
            column: "bad".into(),
            op: ExpectOp::Eq,
            value: serde_json::json!(0),
        };
        assert_eq!(eq_pass.evaluate(&cols, &rows), (true, "0".into()));

        let eq_fail = Expect {
            column: "bad".into(),
            op: ExpectOp::Eq,
            value: serde_json::json!(1),
        };
        assert_eq!(eq_fail.evaluate(&cols, &rows), (false, "0".into()));

        // Case insensitivity
        let eq_case = Expect {
            column: "BAD".into(),
            op: ExpectOp::Eq,
            value: serde_json::json!(0),
        };
        assert_eq!(eq_case.evaluate(&cols, &rows), (true, "0".into()));

        // Neq
        let neq_pass = Expect {
            column: "bad".into(),
            op: ExpectOp::Neq,
            value: serde_json::json!(1),
        };
        assert_eq!(neq_pass.evaluate(&cols, &rows), (true, "0".into()));

        // Gt, Gte, Lt, Lte
        let gt_pass = Expect {
            column: "score".into(),
            op: ExpectOp::Gt,
            value: serde_json::json!(90),
        };
        assert!(gt_pass.evaluate(&cols, &rows).0);

        let lt_pass = Expect {
            column: "score".into(),
            op: ExpectOp::Lt,
            value: serde_json::json!(100),
        };
        assert!(lt_pass.evaluate(&cols, &rows).0);

        // RowsExist, NoRows
        let rows_exist = Expect {
            column: String::new(),
            op: ExpectOp::RowsExist,
            value: serde_json::Value::Null,
        };
        assert!(rows_exist.evaluate(&cols, &rows).0);

        let no_rows = Expect {
            column: String::new(),
            op: ExpectOp::NoRows,
            value: serde_json::Value::Null,
        };
        assert!(!no_rows.evaluate(&cols, &rows).0);

        let empty_rows: Vec<Vec<serde_json::Value>> = vec![];
        assert!(!rows_exist.evaluate(&cols, &empty_rows).0);
        assert!(no_rows.evaluate(&cols, &empty_rows).0);
    }

    #[test]
    fn the_airflow_file_has_only_structure() {
        let mut d = pipeline(vec![step("load", &[]), step("report", &["load"])]);
        d.schedule = Some("0 2 * * *".into());
        d.steps[1].retries = 2;
        d.steps[0].sql = "SELECT '; rm -rf /' -- \"quoted\"".into();
        let file = airflow_file("0a1b2c3d-0000-4000-8000-000000000001", &d);
        assert!(file.contains("dag_id: p_0a1b2c3d000040008000000000000001\n"));
        assert!(file.contains("schedule: \"0 2 * * *\"\n"));
        assert!(file.contains("needs: [load]"));
        assert!(file.contains("retries: 2"));
        assert!(
            !file.contains("rm -rf"),
            "what a step runs never goes into the file"
        );
        assert_eq!(
            file.matches("uses: loamz_airflow.operators.LoamzStep")
                .count(),
            2
        );
    }
    fn with_params(sql: &str) -> Definition {
        let mut d = pipeline(vec![step("a", &[])]);
        d.steps[0].sql = sql.into();
        d.params = vec![
            Param {
                name: "day".into(),
                kind: ParamType::Date,
                default: None,
                description: String::new(),
            },
            Param {
                name: "who".into(),
                kind: ParamType::String,
                default: Some(serde_json::json!("ana")),
                description: String::new(),
            },
            Param {
                name: "n".into(),
                kind: ParamType::Number,
                default: Some(serde_json::json!(3)),
                description: String::new(),
            },
        ];
        d
    }

    #[test]
    fn parameters_are_typed_defaulted_and_written_as_literals() {
        let d = with_params("SELECT * FROM a.b.c WHERE d = ${day} AND w = ${who} LIMIT ${n}");
        assert!(validate(&d).is_ok());
        let given = serde_json::json!({"day": "2026-02-28", "who": "o'brien"});
        let values = resolve_params(&d, given.as_object().unwrap()).unwrap();
        assert_eq!(
            substitute(&d, &d.steps[0].sql, &values).unwrap(),
            "SELECT * FROM a.b.c WHERE d = DATE '2026-02-28' AND w = 'o''brien' LIMIT 3"
        );
        // a value that is not of its type, one that is missing, one nobody declared
        for bad in [
            serde_json::json!({"day": "2026-02-30"}),
            serde_json::json!({"day": "2026-02-28", "n": "3"}),
            serde_json::json!({"who": "x"}),
            serde_json::json!({"day": "2026-02-28", "other": 1}),
            serde_json::json!({"day": "2026-02-28", "who": "a\nb"}),
        ] {
            assert!(
                resolve_params(&d, bad.as_object().unwrap()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_placeholder_must_name_a_parameter_and_a_schedule_needs_defaults() {
        assert!(validate(&with_params("SELECT ${nope}")).is_err());
        assert!(validate(&with_params("SELECT ${n")).is_err());
        let mut d = with_params("SELECT ${day}");
        d.schedule = Some("0 2 * * *".into());
        assert!(
            validate(&d).unwrap_err().contains("needs a default"),
            "nobody gives a scheduled run its values"
        );
        let mut d = with_params("SELECT 1");
        d.max_active_runs = Some(0);
        assert!(validate(&d).is_err());
        d.max_active_runs = Some(4);
        assert!(validate(&d).is_ok());
        assert!(
            airflow_file("0a1b2c3d-0000-4000-8000-000000000001", &d)
                .contains("max_active_runs: 4\n")
        );
        assert!(
            airflow_file("0a1b2c3d-0000-4000-8000-000000000001", &d)
                .contains("is_paused_upon_creation: false")
        );
    }

    #[test]
    fn a_saved_definition_leaves_out_what_is_empty() {
        let d = pipeline(vec![step("a", &[])]);
        let text = serde_json::to_string(&d).unwrap();
        assert!(
            !text.contains("\"file\"") && !text.contains("\"mode\"") && !text.contains("\"needs\"")
        );
        assert!(!text.contains("params") && !text.contains("max_active_runs"));
    }
}
