//! A pipeline's definition and the Airflow file written from it. Pure.
//!
//! The definition is data: steps with what each one runs, and which steps must finish first. The file written for Airflow holds only the
//! structure (ids, order, retries, schedule); what a step runs stays here and is read when the step is dispatched, so nothing a person types
//! ever reaches Airflow's own parser.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

pub const MAX_STEPS: usize = 50;
pub const MAX_EDGES: usize = 200;
pub const MAX_SQL: usize = 16 * 1024;
pub const MAX_RETRIES: u8 = 5;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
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
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub id: String,
    pub kind: StepKind,
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub retries: u8,
    /// `sql`: the statement. `job`: nothing. `import`: nothing.
    #[serde(default)]
    pub sql: String,
    /// `job`: the Python file to run, `catalog.schema.volume/path/to/file.py`. `import`: the file to read, the same way.
    #[serde(default)]
    pub file: String,
    /// `job`: the volume that keeps what it leaves, `catalog.schema.volume`.
    #[serde(default)]
    pub output: String,
    /// `import`: the table to make or add to, `catalog.schema.table`.
    #[serde(default)]
    pub target: String,
    /// `import`: `create` (default), `append` or `replace`.
    #[serde(default)]
    pub mode: String,
    /// `check`: condition expected on the result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
    /// `check`: whether to fail or warn if the condition does not hold (default: fail).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_fail: Option<OnFail>,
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

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    Sql,
    Job,
    Import,
    Ingest,
    Check,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Default)]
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

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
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

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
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
            if split_file(&step.file).is_none() || !step.file.to_ascii_lowercase().ends_with(".py")
            {
                return Err(format!(
                    "step {}: name the Python file as catalog.schema.volume/path.py",
                    step.id
                ));
            }
            if split_object(&step.output).is_none() {
                return Err(format!(
                    "step {}: name the output volume as catalog.schema.volume",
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
        "max_active_runs: 1".to_owned(),
        "is_paused_upon_creation: true".to_owned(),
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
            connection: String::new(),
            tables: Vec::new(),
            key: None,
        }
    }

    fn pipeline(steps: Vec<Step>) -> Definition {
        Definition {
            description: String::new(),
            schedule: None,
            notify: None,
            webhook_ref: None,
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
}
