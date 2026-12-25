use std::cmp::Ordering;

use serde_json::Value;

use crate::bail;
use crate::compat::equal;
use crate::error::Result;
use crate::models::Operator;
use crate::services::execution::extraction::{split_root, walk_path};
use crate::services::execution::send::Outcome;

pub struct Verdict {
    pub passed: bool,
    pub actual: Value,
    pub message: Option<String>,
}

pub fn parse_body(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| text.into())
}

fn resolve(field: &str, outcome: &Outcome) -> Result<Option<Value>> {
    let Some((source, path)) = split_root(field, &["status", "headers", "body", "duration_ms"])
    else {
        bail!("field must start with status, headers, body or duration_ms");
    };
    let mut path = path.to_string();
    let node: Value = match source {
        "status" => outcome.status_code.into(),
        "duration_ms" => outcome.duration_ms.into(),
        "headers" => {
            path = path.to_lowercase();
            outcome.response.headers.clone().into()
        }
        _ => parse_body(&outcome.response.body),
    };
    Ok(walk_path(&node, &path).ok().cloned())
}

fn has_type(value: &Value, name: &str) -> bool {
    match name {
        "null" => value.is_null(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        _ => false,
    }
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(number) if number.is_f64() => "float",
        Value::Number(_) => "int",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

fn is_one_of(value: &Value, options: &Value) -> Result<bool> {
    Ok(match options {
        Value::Array(options) => options.iter().any(|option| equal(value, option)),
        Value::String(text) => value
            .as_str()
            .is_some_and(|value| value.chars().count() == 1 && text.contains(value)),
        Value::Object(map) => value.as_str().is_some_and(|value| map.contains_key(value)),
        other => bail!("'{}' object is not iterable", type_name(other)),
    })
}

fn contains(value: &Value, expected: &Value) -> Result<bool> {
    Ok(match (value, expected) {
        (Value::Array(items), _) => items.iter().any(|item| equal(item, expected)),
        (Value::Object(map), Value::String(key)) => map.contains_key(key),
        (Value::Object(_), Value::Array(_) | Value::Object(_)) => {
            bail!("unhashable type: '{}'", type_name(expected))
        }
        (Value::Object(_), _) => false,
        (Value::String(text), Value::String(part)) => text.contains(part),
        (Value::String(_), _) => bail!(
            "'in <string>' requires string as left operand, not {}",
            type_name(expected)
        ),
        _ => bail!(
            "argument of type '{}' is not a container or iterable",
            type_name(value)
        ),
    })
}

fn less_than(value: &Value, expected: &Value) -> Result<bool> {
    let order = match (value, expected) {
        (Value::Number(a), Value::Number(b)) => match (a.as_i64(), b.as_i64()) {
            (Some(a), Some(b)) => Some(a.cmp(&b)),
            _ => a.as_f64().partial_cmp(&b.as_f64()),
        },
        (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
        _ => bail!(
            "'<' not supported between instances of '{}' and '{}'",
            type_name(value),
            type_name(expected)
        ),
    };
    Ok(order == Some(Ordering::Less))
}

fn compare(operator: Operator, value: Option<&Value>, expected: &Value) -> Result<bool> {
    let Some(value) = value else {
        return Ok(match operator {
            Operator::Exists => *expected == Value::Bool(false),
            Operator::NotEquals | Operator::NotIn => true,
            _ => false,
        });
    };
    match operator {
        Operator::Exists => Ok(*expected != Value::Bool(false)),
        Operator::Equals => Ok(equal(value, expected)),
        Operator::NotEquals => Ok(!equal(value, expected)),
        Operator::In => is_one_of(value, expected),
        Operator::NotIn => is_one_of(value, expected).map(|found| !found),
        Operator::Type => Ok(expected.as_str().is_some_and(|name| has_type(value, name))),
        Operator::Contains => contains(value, expected),
        Operator::LessThan => less_than(value, expected),
    }
}

pub fn evaluate(field: &str, operator: Operator, expected: &Value, outcome: &Outcome) -> Verdict {
    let failed = |message: String| Verdict {
        passed: false,
        actual: Value::Null,
        message: Some(message),
    };
    if field.starts_with("body") && outcome.response.truncated {
        return failed("the response body was truncated".into());
    }
    let compared = resolve(field, outcome).and_then(|value| {
        let passed = compare(operator, value.as_ref(), expected)?;
        Ok((value, passed))
    });
    match compared {
        Err(error) => failed(format!("could not evaluate: {error}")),
        Ok((None, false)) => failed("field is missing".into()),
        Ok((value, passed)) => Verdict {
            passed,
            actual: value.unwrap_or_default(),
            message: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::execution::send::Response;
    use serde_json::json;

    fn check(field: &str, operator: Operator, expected: Value) -> (bool, Value, String) {
        let outcome = Outcome {
            status_code: Some(200),
            duration_ms: Some(12),
            error: None,
            response: Response {
                headers: json!({"x-a": "1"}).as_object().unwrap().clone(),
                body: r#"{"n": 1.0, "t": true, "s": "abc", "l": [1, "x"], "z": null}"#.into(),
                ..Response::default()
            },
        };
        let verdict = evaluate(field, operator, &expected, &outcome);
        (
            verdict.passed,
            verdict.actual,
            verdict.message.unwrap_or_default(),
        )
    }

    #[test]
    fn values_are_compared() {
        use Operator::*;
        for (field, operator, expected, passed) in [
            ("status", Equals, json!(200), true),
            ("status", In, json!([200, 201]), true),
            ("status", NotIn, json!([500]), true),
            ("body.n", Equals, json!(1), true),
            ("body.t", Equals, json!(1), false),
            ("body.n", Type, json!("number"), true),
            ("body.n", Type, json!("integer"), false),
            ("body.z", Type, json!("null"), true),
            ("body.z", Exists, json!(true), true),
            ("body.nope", Exists, json!(false), true),
            ("body.nope", NotEquals, json!(1), true),
            ("body.l", Contains, json!("x"), true),
            ("body.s", Contains, json!("bc"), true),
            ("headers.X-A", Equals, json!("1"), true),
            ("duration_ms", LessThan, json!(12.5), true),
            ("duration_ms", LessThan, json!(12), false),
        ] {
            assert_eq!(
                check(field, operator, expected.clone()).0,
                passed,
                "{field} {expected}"
            );
        }
    }

    #[test]
    fn failures_are_explained() {
        use Operator::*;
        let message = |field, operator, expected| check(field, operator, expected).2;
        assert_eq!(message("body.nope", Equals, json!(1)), "field is missing");
        assert_eq!(
            message("cookies.a", Equals, json!(1)),
            "could not evaluate: field must start with status, headers, body or duration_ms"
        );
        assert_eq!(
            message("body.s", LessThan, json!(1)),
            "could not evaluate: '<' not supported between instances of 'str' and 'int'"
        );
        assert_eq!(
            message("status", In, json!(200)),
            "could not evaluate: 'int' object is not iterable"
        );
    }
}
