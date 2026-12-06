//! Bind named function arguments as SQL AST literals, never as SQL text.

use std::ops::ControlFlow;

use serde_json::Value;
use sqlparser::{
    ast::{Expr, VisitMut, VisitorMut},
    dialect::GenericDialect,
    parser::Parser,
};

use super::model::{Definition, validate_arguments};

struct Binder<'a> {
    definition: &'a Definition,
    arguments: &'a serde_json::Map<String, Value>,
    invalid: bool,
}

impl VisitorMut for Binder<'_> {
    type Break = ();

    fn pre_visit_expr(&mut self, expression: &mut Expr) -> ControlFlow<()> {
        use sqlparser::ast::Value as Literal;
        let Expr::Value(value) = expression else {
            return ControlFlow::Continue(());
        };
        let Literal::Placeholder(name) = &value.value else {
            return ControlFlow::Continue(());
        };
        let Some(name) = name.strip_prefix(':') else {
            self.invalid = true;
            return ControlFlow::Break(());
        };
        if !self
            .definition
            .parameters
            .iter()
            .any(|parameter| parameter.name == name)
        {
            self.invalid = true;
            return ControlFlow::Break(());
        }
        let literal = match self.arguments.get(name) {
            None => Literal::Null,
            Some(Value::String(s)) => Literal::SingleQuotedString(s.clone()),
            Some(Value::Bool(b)) => Literal::Boolean(*b),
            Some(Value::Number(n)) => Literal::Number(n.to_string(), false),
            Some(_) => {
                self.invalid = true;
                return ControlFlow::Break(());
            }
        };
        *expression = Expr::Value(literal.with_empty_span());
        ControlFlow::Continue(())
    }
}

/// Parse with the dialect Polars SQL uses, bind literals in the syntax tree, then run the SQL guard.
pub fn bind(definition: &Definition, arguments: &Value) -> Result<String, String> {
    validate_arguments(definition, arguments).map_err(str::to_owned)?;
    let object = arguments.as_object().ok_or("arguments must be an object")?;
    let mut statements = Parser::parse_sql(&GenericDialect {}, &definition.body)
        .map_err(|_| "the function is not valid SQL".to_owned())?;
    if statements.len() != 1 {
        return Err("the function needs one statement".into());
    }
    let mut binder = Binder {
        definition,
        arguments: object,
        invalid: false,
    };
    let _ = statements.visit(&mut binder);
    if binder.invalid {
        return Err("an SQL placeholder is not declared".into());
    }
    let statement = statements[0].to_string();
    crate::compute::sql::analyze(&statement)?;
    Ok(statement)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn injected_sql_stays_one_string_literal() {
        let definition: Definition = serde_json::from_value(json!({"language":"sql", "description":"", "body":"select :x", "reads":[], "parameters":[{"name":"x", "type":"string", "required":true, "description":""}]})).expect("definition");
        let statement = bind(&definition, &json!({"x":"x'; DROP TABLE a.b.c; --"})).expect("bound");
        assert!(statement.contains("x''; DROP TABLE"));
        assert!(crate::compute::sql::analyze(&statement).is_ok());
        assert!(bind(&definition, &json!({"x": 1})).is_err());
    }
}
