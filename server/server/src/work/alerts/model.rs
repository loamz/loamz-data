//! Alert definitions, conditions, cadences and validation. Pure rules.

use croner::{
    Cron,
    parser::{CronParser, Seconds},
};
use jiff::{Timestamp, tz::TimeZone};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const MAX_NAME: usize = 120;
pub const MAX_SQL: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConditionOp {
    Gt,
    Gte,
    Lt,
    Lte,
    Eq,
    Neq,
    RowsExist,
    NoRows,
}

impl ConditionOp {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gt => ">",
            Self::Gte => ">=",
            Self::Lt => "<",
            Self::Lte => "<=",
            Self::Eq => "==",
            Self::Neq => "!=",
            Self::RowsExist => "rows_exist",
            Self::NoRows => "no_rows",
        }
    }

    #[must_use]
    pub fn needs_column(self) -> bool {
        !matches!(self, Self::RowsExist | Self::NoRows)
    }
}

impl Serialize for ConditionOp {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ConditionOp {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        match s.as_str() {
            ">" => Ok(Self::Gt),
            ">=" => Ok(Self::Gte),
            "<" => Ok(Self::Lt),
            "<=" => Ok(Self::Lte),
            "==" | "=" => Ok(Self::Eq),
            "!=" => Ok(Self::Neq),
            "rows_exist" => Ok(Self::RowsExist),
            "no_rows" => Ok(Self::NoRows),
            other => Err(serde::de::Error::custom(format!(
                "unknown condition op '{other}', expected >, >=, <, <=, ==, !=, rows_exist, or no_rows"
            ))),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, utoipa::ToSchema)]
pub struct AlertCondition {
    #[serde(default)]
    pub column: String,
    #[schema(value_type = String)]
    pub op: ConditionOp,
    #[serde(default)]
    pub value: serde_json::Value,
}

impl AlertCondition {
    /// Evaluates this condition against query result columns and rows.
    /// Returns `(condition_met, actual_value_representation)`.
    #[must_use]
    pub fn evaluate(&self, columns: &[String], rows: &[Vec<serde_json::Value>]) -> (bool, String) {
        match self.op {
            ConditionOp::NoRows => (rows.is_empty(), format!("{} rows", rows.len())),
            ConditionOp::RowsExist => (!rows.is_empty(), format!("{} rows", rows.len())),
            ConditionOp::Eq
            | ConditionOp::Neq
            | ConditionOp::Gt
            | ConditionOp::Gte
            | ConditionOp::Lt
            | ConditionOp::Lte => {
                if rows.is_empty() {
                    return (false, "no rows".to_owned());
                }
                let Some(col_idx) = columns
                    .iter()
                    .position(|c| c.eq_ignore_ascii_case(&self.column))
                else {
                    return (false, format!("column '{}' not found", self.column));
                };
                let cell = rows[0].get(col_idx).unwrap_or(&serde_json::Value::Null);
                let actual_str = match cell {
                    serde_json::Value::Null => "null".to_owned(),
                    serde_json::Value::Bool(b) => b.to_string(),
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                let met = match self.op {
                    ConditionOp::Eq => values_equal(cell, &self.value),
                    ConditionOp::Neq => !values_equal(cell, &self.value),
                    ConditionOp::Gt => compare_num(cell, &self.value).is_some_and(|cmp| cmp > 0),
                    ConditionOp::Gte => compare_num(cell, &self.value).is_some_and(|cmp| cmp >= 0),
                    ConditionOp::Lt => compare_num(cell, &self.value).is_some_and(|cmp| cmp < 0),
                    ConditionOp::Lte => compare_num(cell, &self.value).is_some_and(|cmp| cmp <= 0),
                    ConditionOp::NoRows | ConditionOp::RowsExist => unreachable!(),
                };
                (met, actual_str)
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

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
#[schema(as = NotifyConfig)]
#[serde(tag = "kind")]
pub enum NotifyConfig {
    #[serde(rename = "webhook")]
    Webhook {
        #[serde(rename = "ref")]
        reference: String,
    },
    #[serde(rename = "email")]
    Email { to: Vec<String> },
}

#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Alert {
    pub id: String,
    pub org_id: String,
    pub workspace_id: String,
    pub name: String,
    pub owner: String,
    pub sql: String,
    pub condition: AlertCondition,
    pub cadence_kind: String,
    pub cadence: String,
    pub notify: NotifyConfig,
    pub state: String,
    pub last_checked_ms: i64,
    pub last_state: String,
    pub last_value: String,
    pub shared: bool,
    pub next_run_ms: i64,
    pub last_error: String,
    pub created_ms: i64,
    pub updated_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AlertHistoryItem {
    pub id: String,
    pub alert_id: String,
    pub workspace_id: String,
    pub checked_ms: i64,
    pub value: String,
    pub verdict: String,
    pub notified: bool,
    pub error: String,
}

#[derive(Clone, Debug, Deserialize, utoipa::ToSchema)]
#[schema(as = NewAlert)]
pub struct Draft {
    pub name: String,
    pub sql: String,
    pub condition: AlertCondition,
    pub cron: Option<String>,
    pub interval_seconds: Option<i64>,
    pub notify: NotifyConfig,
    #[serde(default)]
    pub shared: bool,
}

#[derive(Clone, Debug, Deserialize, utoipa::ToSchema)]
#[schema(as = UpdateAlert)]
pub struct UpdateDraft {
    pub name: Option<String>,
    pub sql: Option<String>,
    pub condition: Option<AlertCondition>,
    pub cron: Option<String>,
    pub interval_seconds: Option<i64>,
    pub notify: Option<NotifyConfig>,
    pub shared: Option<bool>,
}

/// A name goes into mail subjects: nothing in it may end a line.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= MAX_NAME
        && !name.chars().any(char::is_control)
}

#[must_use]
pub fn problem(d: &Draft) -> Option<&'static str> {
    if !valid_name(&d.name) {
        return Some("an alert needs a name of at most 120 characters, on one line");
    }
    if d.sql.trim().is_empty() {
        return Some("an alert needs a query statement");
    }
    if d.sql.len() > MAX_SQL {
        return Some("that query is too long to save");
    }
    if d.condition.op.needs_column() && d.condition.column.trim().is_empty() {
        return Some("the alert condition needs a column name");
    }
    match (&d.cron, d.interval_seconds) {
        (Some(_), None) => {}
        (None, Some(s)) if (60..=31_536_000).contains(&s) => {}
        (None, Some(_)) => return Some("interval must be between 60 seconds and 365 days"),
        _ => return Some("give exactly one of cron or interval_seconds"),
    }
    match &d.notify {
        NotifyConfig::Webhook { reference } if reference.trim().is_empty() => {
            Some("webhook notification needs a secret reference")
        }
        NotifyConfig::Email { to } if to.is_empty() || to.iter().any(|e| e.trim().is_empty()) => {
            Some("email notification needs at least one recipient address")
        }
        _ => None,
    }
}

pub fn cron_expression(expression: &str) -> Result<String, &'static str> {
    let parts: Vec<&str> = expression.split_whitespace().collect();
    let normalized = match parts.len() {
        5 => format!("0 {expression}"),
        6 => expression.to_owned(),
        7 => parts[..6].join(" "),
        _ => return Err("cron expression must have 5 or 6 fields"),
    };
    schedule(&normalized)?;
    Ok(normalized)
}

/// Six fields, seconds first; days of the week count as in cron everywhere (0 and 7 are Sunday, 1 is Monday).
fn schedule(expression: &str) -> Result<Cron, &'static str> {
    CronParser::builder()
        .seconds(Seconds::Required)
        .build()
        .parse(expression)
        .map_err(|_| "cron expression is not valid")
}

pub fn next_fire_ms(kind: &str, cadence: &str, after_ms: i64) -> Result<i64, &'static str> {
    match kind {
        "interval" => {
            let seconds = cadence
                .parse::<i64>()
                .map_err(|_| "interval must be a whole number of seconds")?;
            if !(60..=31_536_000).contains(&seconds) {
                return Err("interval must be between 60 seconds and 365 days");
            }
            after_ms
                .checked_add(seconds * 1000)
                .ok_or("next interval is out of range")
        }
        "cron" => {
            let expression = cron_expression(cadence)?;
            let after = Timestamp::from_millisecond(after_ms)
                .map_err(|_| "cron start time is out of range")?
                .to_zoned_datetime(TimeZone::UTC);
            schedule(&expression)?
                .find_next_occurrence(&after, false)
                .map(|next| next.timestamp().as_millisecond())
                .map_err(|_| "cron has no future firing")
        }
        _ => Err("schedule cadence must be cron or interval"),
    }
}

pub fn next_after_due(
    kind: &str,
    cadence: &str,
    due_ms: i64,
    now: i64,
) -> Result<i64, &'static str> {
    if kind == "interval" {
        let seconds = cadence
            .parse::<i64>()
            .map_err(|_| "interval must be a whole number of seconds")?;
        if !(60..=31_536_000).contains(&seconds) {
            return Err("interval must be between 60 seconds and 365 days");
        }
        let period = seconds * 1000;
        let periods = (now.saturating_sub(due_ms) / period).saturating_add(1);
        due_ms
            .checked_add(period.saturating_mul(periods))
            .ok_or("next interval is out of range")
    } else {
        next_fire_ms(kind, cadence, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::similar_names)]
    fn condition_evaluation_operators() {
        let cols = vec!["orders".to_owned(), "name".to_owned()];
        let rows = vec![vec![serde_json::json!(150), serde_json::json!("Acme")]];

        // gt
        let cond_gt = AlertCondition {
            column: "orders".into(),
            op: ConditionOp::Gt,
            value: serde_json::json!(100),
        };
        assert_eq!(cond_gt.evaluate(&cols, &rows), (true, "150".into()));

        // gte
        let cond_gte = AlertCondition {
            column: "orders".into(),
            op: ConditionOp::Gte,
            value: serde_json::json!(150),
        };
        assert_eq!(cond_gte.evaluate(&cols, &rows), (true, "150".into()));

        // lt
        let cond_lt = AlertCondition {
            column: "orders".into(),
            op: ConditionOp::Lt,
            value: serde_json::json!(100),
        };
        assert_eq!(cond_lt.evaluate(&cols, &rows), (false, "150".into()));

        // lte
        let cond_lte = AlertCondition {
            column: "orders".into(),
            op: ConditionOp::Lte,
            value: serde_json::json!(150),
        };
        assert_eq!(cond_lte.evaluate(&cols, &rows), (true, "150".into()));

        // eq
        let cond_eq = AlertCondition {
            column: "orders".into(),
            op: ConditionOp::Eq,
            value: serde_json::json!(150),
        };
        assert_eq!(cond_eq.evaluate(&cols, &rows), (true, "150".into()));

        // neq
        let cond_neq = AlertCondition {
            column: "orders".into(),
            op: ConditionOp::Neq,
            value: serde_json::json!(100),
        };
        assert_eq!(cond_neq.evaluate(&cols, &rows), (true, "150".into()));

        // rows_exist and no_rows
        let cond_exist = AlertCondition {
            column: String::new(),
            op: ConditionOp::RowsExist,
            value: serde_json::Value::Null,
        };
        assert_eq!(cond_exist.evaluate(&cols, &rows), (true, "1 rows".into()));

        let cond_norows = AlertCondition {
            column: String::new(),
            op: ConditionOp::NoRows,
            value: serde_json::Value::Null,
        };
        assert_eq!(cond_norows.evaluate(&cols, &rows), (false, "1 rows".into()));

        let empty_rows: Vec<Vec<serde_json::Value>> = vec![];
        assert_eq!(
            cond_exist.evaluate(&cols, &empty_rows),
            (false, "0 rows".into())
        );
        assert_eq!(
            cond_norows.evaluate(&cols, &empty_rows),
            (true, "0 rows".into())
        );
    }

    #[test]
    fn draft_validation() {
        let valid = Draft {
            name: "High Orders".into(),
            sql: "SELECT count(*) AS orders FROM sales".into(),
            condition: AlertCondition {
                column: "orders".into(),
                op: ConditionOp::Gt,
                value: serde_json::json!(100),
            },
            cron: None,
            interval_seconds: Some(300),
            notify: NotifyConfig::Webhook {
                reference: "loamz-data/hooks#team".into(),
            },
            shared: true,
        };
        assert!(problem(&valid).is_none());

        let mut bad_name = valid.clone();
        bad_name.name = String::new();
        assert!(problem(&bad_name).is_some());

        let mut bad_cadence = valid.clone();
        bad_cadence.cron = Some("*/5 * * * *".into());
        bad_cadence.interval_seconds = Some(300);
        assert!(problem(&bad_cadence).is_some());

        let mut bad_interval = valid.clone();
        bad_interval.cron = None;
        bad_interval.interval_seconds = Some(10);
        assert!(problem(&bad_interval).is_some());

        let mut bad_email = valid.clone();
        bad_email.notify = NotifyConfig::Email { to: vec![] };
        assert!(problem(&bad_email).is_some());
    }

    #[test]
    fn cron_uses_utc_and_intervals_coalesce_missed_ticks() {
        assert_eq!(next_fire_ms("cron", "0 9 * * *", 0), Ok(9 * 60 * 60 * 1000));
        // 1970-01-01 was a Thursday: day 1 is the Monday four days later.
        assert_eq!(
            next_fire_ms("cron", "0 9 * * 1", 0),
            Ok((4 * 24 + 9) * 60 * 60 * 1000)
        );
        assert_eq!(
            next_after_due("interval", "60", 1_000, 301_000),
            Ok(361_000)
        );
        assert!(next_fire_ms("interval", "59", 0).is_err());
    }
}
