use std::sync::LazyLock;

use regex::Regex;
use rusqlite::{Connection, params};
use serde_json::{Map, Value};

use super::records::{get_execution, load_payload};
use super::send::Response;
use crate::compat::{dumps, quoted, text};
use crate::db::first;
use crate::error::Result;
use crate::models::{Environment, Id};
use crate::services::apis::get_api;
use crate::services::environments::{NewVariable, ensure_active_environment, upsert_variables};
use crate::{bail, tool_error};

static SENSITIVE_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("(?i)token|secret|passw|key|auth|cookie|session|credential|jwt").unwrap()
});

pub fn is_sensitive_name(name: &str) -> bool {
    SENSITIVE_NAME.is_match(name)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Segment {
    Name(String),
    Index(usize),
}

impl Segment {
    pub fn repr(&self) -> String {
        match self {
            Segment::Name(name) => quoted(name),
            Segment::Index(index) => index.to_string(),
        }
    }

    fn step_into<'a>(&self, node: &'a Value) -> Option<&'a Value> {
        match (node, self) {
            (Value::Object(map), Segment::Name(name)) => map.get(name),
            (Value::Object(map), Segment::Index(index)) => map.get(&index.to_string()),
            (Value::Array(items), Segment::Index(index)) => items.get(*index),
            (Value::Array(items), Segment::Name(name)) => {
                let digits = name.bytes().all(|byte| byte.is_ascii_digit());
                items.get(name.parse::<usize>().ok().filter(|_| digits)?)
            }
            _ => None,
        }
    }
}

pub fn path_segments(path: &str) -> Result<Vec<Segment>> {
    let mut segments = Vec::new();
    let mut rest = path;
    while !rest.is_empty() {
        let (segment, after) =
            next_segment(rest).ok_or_else(|| tool_error!("Invalid path near {}", quoted(rest)))?;
        segments.push(segment);
        rest = after;
    }
    Ok(segments)
}

fn next_segment(path: &str) -> Option<(Segment, &str)> {
    let name = path.strip_prefix('.').unwrap_or(path);
    let end = name.find(['.', '[', ']']).unwrap_or(name.len());
    if end > 0 {
        return Some((Segment::Name(name[..end].to_string()), &name[end..]));
    }
    let inner = path.strip_prefix('[')?;
    let quote = inner.chars().next()?;
    if quote == '"' || quote == '\'' {
        let end = inner[1..].find(&format!("{quote}]"))? + 1;
        return Some((Segment::Name(inner[1..end].to_string()), &inner[end + 2..]));
    }
    let end = inner.find(']')?;
    let digits = inner[..end].bytes().all(|byte| byte.is_ascii_digit());
    let index = inner[..end].parse().ok().filter(|_| digits)?;
    Some((Segment::Index(index), &inner[end + 1..]))
}

pub fn walk_path<'a>(node: &'a Value, path: &str) -> Result<&'a Value> {
    path_segments(path)?.iter().try_fold(node, |node, segment| {
        segment
            .step_into(node)
            .ok_or_else(|| tool_error!("nothing at {}", segment.repr()))
    })
}

pub fn split_root<'a>(expression: &'a str, roots: &[&str]) -> Option<(&'a str, &'a str)> {
    let root = roots.iter().find(|root| {
        expression
            .strip_prefix(**root)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[']))
    })?;
    Some(expression.split_at(root.len()))
}

pub fn extract_value(expression: &str, status: Option<i64>, response: &Response) -> Result<String> {
    let roots = ["status", "headers", "cookies", "body", "$"];
    let Some((source, rest)) = split_root(expression.trim(), &roots) else {
        bail!("must start with status, headers, cookies, body or $");
    };
    let value = match source {
        "status" if !rest.is_empty() => bail!("status has no fields"),
        "status" => status.into(),
        "headers" | "cookies" => {
            let (values, path) = match source {
                "headers" => (&response.headers, rest.to_lowercase()),
                _ => (&response.cookies, rest.to_string()),
            };
            walk_path(&values.clone().into(), &path)?.clone()
        }
        _ => {
            if response.truncated {
                bail!("the response body was truncated");
            }
            let document = match serde_json::from_str(&response.body) {
                Ok(document) => document,
                Err(_) if rest.is_empty() => Value::String(response.body.clone()),
                Err(_) => bail!("the response body is not JSON"),
            };
            walk_path(&document, rest)?.clone()
        }
    };
    match value {
        Value::Null => bail!("the value is missing or null"),
        Value::String(text) => Ok(text),
        other => Ok(dumps(&other)),
    }
}

pub fn extract_variables(
    db: &Connection,
    execution_id: Id,
    mappings: &Map<String, Value>,
    secret: Option<bool>,
) -> Result<Environment> {
    let execution = get_execution(db, execution_id)?;
    let Some(api_id) = execution.api_id else {
        bail!("That request was sent without api_id, so there is nowhere to save variables");
    };
    if mappings.is_empty() {
        bail!("mappings must not be empty");
    }
    let response = load_payload(&execution)?.response;

    let mut variables = Vec::new();
    for (name, expression) in mappings {
        let expression = text(expression);
        let value = extract_value(&expression, execution.status_code, &response)
            .map_err(|error| tool_error!("{name} ({expression}): {error}"))?;
        let is_secret =
            secret.unwrap_or_else(|| is_sensitive_name(&format!("{name} {expression}")));
        variables.push(NewVariable {
            key: name.clone(),
            value,
            is_secret,
        });
    }

    let environment = match first(db, "WHERE id = ?", [execution.environment_id])? {
        Some(environment) => environment,
        None => {
            let environment = ensure_active_environment(db, &get_api(db, api_id)?)?;
            db.execute(
                "UPDATE request_executions SET environment_id = ? WHERE id = ?",
                params![environment.id, execution.id],
            )?;
            environment
        }
    };
    upsert_variables(db, environment.id, &variables)?;
    Ok(environment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_are_split() {
        let name = |text: &str| Segment::Name(text.to_string());
        let segments = path_segments(r#".data.items[0]["user.id"]['x"]y'].z"#).unwrap();
        let expected = [
            name("data"),
            name("items"),
            Segment::Index(0),
            name("user.id"),
            name("x\"]y"),
            name("z"),
        ];
        assert_eq!(segments, expected);
        for path in ["a..b", "[x]", "[0", "a]", ".", "[]"] {
            assert!(path_segments(path).is_err(), "{path}");
        }
    }

    #[test]
    fn values_are_extracted() {
        let response = Response {
            headers: json!({"x-id": "h1"}).as_object().unwrap().clone(),
            cookies: json!({"Sid": "c1"}).as_object().unwrap().clone(),
            body: r#"{"items": [{"id": 5, "a.b": null}], "0": {"ok": true}}"#.to_string(),
            truncated: false,
        };
        let value = |expression: &str| {
            extract_value(expression, Some(201), &response).unwrap_or_else(|e| format!("! {e}"))
        };
        for (expression, expected) in [
            ("status", "201"),
            (" headers.X-Id ", "h1"),
            ("cookies.Sid", "c1"),
            ("body.items[0].id", "5"),
            ("$.items.0.id", "5"),
            ("body[0]", "{\"ok\": true}"),
            ("body.items[0]['a.b']", "! the value is missing or null"),
            ("body.items[3]", "! nothing at 3"),
            ("body.nope", "! nothing at 'nope'"),
            ("status.x", "! status has no fields"),
            (
                "bodyx",
                "! must start with status, headers, cookies, body or $",
            ),
        ] {
            assert_eq!(value(expression), expected, "{expression}");
        }
    }
}
