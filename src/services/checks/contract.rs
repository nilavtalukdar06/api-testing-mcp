use jsonschema::Draft;
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::json_schema::Checker;
use super::responses::{StoredResponse, load_response};
use crate::bail;
use crate::compat::{get, text, truthy, unquote};
use crate::db::first;
use crate::error::Result;
use crate::models::{Environment, Id};
use crate::schemas::{ContractResult, Violation};
use crate::services::apis::get_api;
use crate::services::discovery::require_spec;
use crate::services::generation::context::spec_base_path;
use crate::services::openapi::{Operation, extract_operations};
use crate::services::validation::split_url;

const DATA_KEYS: [&str; 5] = ["example", "examples", "default", "enum", "const"];

pub fn match_operation<'a>(
    operations: impl Iterator<Item = &'a Operation> + Clone,
    method: &str,
    paths: &[String],
) -> Option<&'a Operation> {
    paths.iter().find_map(|path| {
        let mut best: Option<(usize, &Operation)> = None;
        for operation in operations
            .clone()
            .filter(|operation| operation.method == method)
        {
            let literals = literal_segments(&operation.path, path);
            if literals.is_some_and(|count| best.is_none_or(|(most, _)| count > most)) {
                best = literals.map(|count| (count, operation));
            }
        }
        best.map(|(_, operation)| operation)
    })
}

fn literal_segments(template: &str, path: &str) -> Option<usize> {
    let parts: Vec<_> = template.trim_end_matches('/').split('/').collect();
    let segments: Vec<_> = path.trim_end_matches('/').split('/').collect();
    if parts.len() != segments.len() {
        return None;
    }
    let mut literals = 0;
    for (part, segment) in parts.into_iter().zip(segments) {
        if part == segment {
            literals += 1;
        } else if !segment_fits(part, segment) {
            return None;
        }
    }
    Some(literals)
}

fn segment_fits(part: &str, segment: &str) -> bool {
    let Some((start, rest)) = part.split_once('{') else {
        return false;
    };
    let Some(mut left) = segment.strip_prefix(start) else {
        return false;
    };
    let mut rest = Some(rest);
    while let Some(parameter) = rest {
        let Some((_, after)) = parameter.split_once('}') else {
            return false;
        };
        let (literal, next) = match after.split_once('{') {
            Some((literal, next)) => (literal, Some(next)),
            None => (after, None),
        };
        let Some(first) = left.chars().next() else {
            return false;
        };
        let least = first.len_utf8();
        let found = match next {
            Some(_) => left[least..].find(literal).map(|at| at + least),
            None => left
                .len()
                .checked_sub(literal.len())
                .filter(|at| *at >= least && left.ends_with(literal)),
        };
        let Some(at) = found else { return false };
        left = &left[at + literal.len()..];
        rest = next;
    }
    true
}

pub fn candidate_paths(url: &str, base_urls: &[String], spec_base: &str) -> Vec<String> {
    let path = match unquote(split_url(url).1) {
        path if path.is_empty() => "/".to_string(),
        path => path,
    };
    let strip = |value: &str, prefix: &str| match value.strip_prefix(prefix) {
        Some("") if !prefix.is_empty() => "/".to_string(),
        Some(rest) if rest.starts_with('/') => rest.to_string(),
        _ => value.to_string(),
    };
    let mut stripped: Vec<_> = base_urls
        .iter()
        .map(|base| strip(&path, split_url(base).1.trim_end_matches('/')))
        .collect();
    stripped.push(path);
    let mut candidates: Vec<_> = stripped.iter().map(|path| strip(path, spec_base)).collect();
    candidates.append(&mut stripped);
    let mut unique = Vec::new();
    for candidate in candidates {
        if !unique.contains(&candidate) {
            unique.push(candidate);
        }
    }
    unique
}

fn to_json_schema(node: &Value) -> Value {
    let map = match node {
        Value::Array(items) => return items.iter().map(to_json_schema).collect(),
        Value::Object(map) => map,
        other => return other.clone(),
    };
    let mut result: Map<_, _> = map
        .iter()
        .map(|(key, value)| {
            let is_data = DATA_KEYS.contains(&key.as_str());
            (
                key.clone(),
                if is_data {
                    value.clone()
                } else {
                    to_json_schema(value)
                },
            )
        })
        .collect();

    for key in ["exclusiveMinimum", "exclusiveMaximum"] {
        if let Some(limit) = result.get_mut(key).filter(|limit| limit.is_number()) {
            *limit = truthy(limit).into();
        }
    }
    if result.get("required").is_some_and(Value::is_boolean) {
        result.shift_remove("required");
    }

    if let (Some(Value::Object(properties)), Some(Value::Array(required))) =
        (result.get("properties"), result.get("required"))
    {
        let write_only = |name: &Value| {
            let property = name.as_str().and_then(|name| properties.get(name));
            property.and_then(|property| get(property, "writeOnly")) == Some(&Value::Bool(true))
        };
        let required: Vec<_> = required
            .iter()
            .filter(|name| !write_only(name))
            .cloned()
            .collect();
        if required.is_empty() {
            result.shift_remove("required");
        } else {
            result.insert("required".to_string(), required.into());
        }
    }
    let nullable = ["nullable", "x-nullable"].map(|key| result.get(key) == Some(&true.into()));
    if nullable.contains(&true) {
        result.shift_remove("nullable");
        result.shift_remove("x-nullable");
        return json!({"anyOf": [result, {"type": "null"}]});
    }
    result.into()
}

fn schema_violations(
    document: &Value,
    schema: &Value,
    response: &StoredResponse,
    body: &Value,
) -> Result<(usize, Vec<Violation>)> {
    let modern = get(document, "openapi").is_some_and(|version| text(version).starts_with("3.1"));
    let convert = |node: &Value| {
        if modern {
            node.clone()
        } else {
            to_json_schema(node)
        }
    };
    let convert_all = |schemas: &Value| -> Value {
        let schemas = schemas.as_object().into_iter().flatten();
        schemas
            .map(|(name, schema)| (name.clone(), convert(schema)))
            .collect()
    };
    let mut root = json!({"allOf": [{"$ref": "#/x-response"}], "x-response": convert(schema)});
    if let Some(components) = get(document, "components") {
        root["components"] = components.clone();
        root["components"]["schemas"] = convert_all(&components["schemas"]);
    }
    if let Some(definitions) = get(document, "definitions") {
        root["definitions"] = convert_all(definitions);
    }
    let draft = if modern {
        Draft::Draft202012
    } else {
        Draft::Draft4
    };
    Ok(Checker::new(&root, draft)?.check(body, response))
}

fn documented_response(responses: &Map<String, Value>, status: i64) -> Option<&Value> {
    let class = status / 100;
    let keys = [
        status.to_string(),
        format!("{class}XX"),
        format!("{class}xx"),
        "default".into(),
    ];
    keys.iter().find_map(|key| responses.get(key))
}

fn media_matches(documented: &str, actual: &str) -> bool {
    let documented = documented
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let (kind, subtype) = documented.split_once('/').unwrap_or((&documented, ""));
    let (actual_kind, actual_subtype) = actual.split_once('/').unwrap_or((actual, ""));
    (kind == "*" || kind == actual_kind) && (subtype == "*" || subtype == actual_subtype)
}

#[derive(Default)]
struct Findings {
    violations: Vec<Violation>,
    count: usize,
    warnings: Vec<String>,
}

impl Findings {
    fn violate(&mut self, location: &str, rule: &str, message: String) {
        self.count += 1;
        self.violations.push(Violation {
            location: location.into(),
            message,
            rule: rule.into(),
        });
    }
}

pub fn validate_contract(db: &Connection, api_id: Id, execution_id: Id) -> Result<ContractResult> {
    let api = get_api(db, api_id)?;
    let response = load_response(db, execution_id)?;
    let execution = &response.execution;
    if execution.api_id.is_some_and(|own| own != api.id) {
        bail!("That execution belongs to a different API");
    }
    let document = require_spec(db, api_id)?.spec_document;

    let environment: Option<Environment> = match execution.environment_id {
        Some(id) => first(db, "WHERE id = ?", [id])?,
        None => api.active_environment(db)?,
    };
    let mut base_urls: Vec<_> = environment.into_iter().map(|e| e.base_url).collect();
    base_urls.push(api.base_url);
    let paths = candidate_paths(&execution.url, &base_urls, &spec_base_path(&document));
    let operations = extract_operations(&document);
    let operation = match_operation(operations.values(), &execution.method, &paths);

    let mut findings = Findings::default();
    match operation {
        Some(operation) => check(&document, operation, &response, &mut findings)?,
        None => {
            let message = format!("The spec has no {} {}", execution.method, paths[0]);
            findings.violate("request", "endpoint", message);
        }
    }
    Ok(ContractResult {
        valid: findings.violations.is_empty(),
        endpoint: operation.map(Operation::label),
        status_code: response.status_code,
        violations: findings.violations,
        violation_count: findings.count,
        warnings: findings.warnings,
    })
}

fn check(
    document: &Value,
    operation: &Operation,
    response: &StoredResponse,
    findings: &mut Findings,
) -> Result<()> {
    let status = response.status_code;
    let Some(documented) = documented_response(&operation.response_schema, status) else {
        let listed: Vec<_> = operation
            .response_schema
            .keys()
            .map(String::as_str)
            .collect();
        let listed = if listed.is_empty() {
            "none".to_string()
        } else {
            listed.join(", ")
        };
        let message = format!("Status {status} is not documented (listed: {listed})");
        findings.violate("status", "status", message);
        return Ok(());
    };

    let received = &response.outcome.response;
    let media = received
        .headers
        .get("content-type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let media = media
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    if response.execution.method == "HEAD" {
        return Ok(());
    }
    let content = documented["content"]
        .as_object()
        .filter(|content| !content.is_empty());
    let Some(content) = content else {
        if !received.body.is_empty() {
            findings.warnings.push(format!(
                "The spec describes no body for {status}, but one was sent"
            ));
        }
        return Ok(());
    };
    if received.body.is_empty() {
        findings.violate(
            "body",
            "body",
            "The spec describes a body, but none was sent".into(),
        );
        return Ok(());
    }
    let Some((_, schema)) = content.iter().find(|(key, _)| media_matches(key, &media)) else {
        let got = if media.is_empty() {
            "no content type"
        } else {
            &media
        };
        let documented: Vec<_> = content.keys().map(String::as_str).collect();
        let message = format!("Got {got}; documented: {}", documented.join(", "));
        findings.violate("headers.content-type", "content-type", message);
        return Ok(());
    };

    if !truthy(schema) || get(schema, "type").is_some_and(|kind| kind == "file") {
        findings
            .warnings
            .push("The spec gives no schema for this body, so it was not checked".into());
    } else if !media.contains("json") {
        findings.warnings.push(format!(
            "Bodies of type {media} are not checked against the schema"
        ));
    } else if received.truncated {
        findings
            .warnings
            .push("The stored body was truncated, so it was not checked".into());
    } else if let Some(body) = response.json()? {
        let (count, violations) = schema_violations(document, schema, response, &body)?;
        findings.count = count;
        findings.violations = violations;
    } else {
        let message = "The body is declared as JSON but does not parse";
        findings.violate("body", "json", message.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_fit_templates() {
        for (part, segment, expected) in [
            ("{id}", "5", true),
            ("{id}", "", false),
            ("report-{id}.pdf", "report-7.pdf", true),
            ("report-{id}.pdf", "report-.pdf", false),
            ("{a}-{b}", "x-y-z", true),
            ("{a}-{b}", "xy", false),
            ("users", "user", false),
            ("{a}é", "éé", true),
        ] {
            assert_eq!(segment_fits(part, segment), expected, "{part} {segment}");
        }
        assert_eq!(literal_segments("/users/{id}/", "/users/5"), Some(2));
        assert_eq!(literal_segments("/users/me", "/users/5"), None);
    }

    #[test]
    fn paths_lose_their_prefixes() {
        let bases = [
            "http://a.test/api/".to_string(),
            "http://a.test".to_string(),
        ];
        assert_eq!(
            candidate_paths("http://a.test/api/v1/x%20y?q=1", &bases, "/v1"),
            ["/x y", "/api/v1/x y", "/v1/x y"]
        );
        assert_eq!(candidate_paths("http://a.test", &[], ""), ["/"]);
    }

    #[test]
    fn openapi_keywords_are_rewritten() {
        let given = json!({
            "type": "object", "required": ["a", "b"],
            "properties": {
                "a": {"type": "string", "nullable": true},
                "b": {"writeOnly": true},
                "c": {"required": true, "minimum": 1, "exclusiveMinimum": 1},
            },
        });
        let expected = json!({
            "type": "object", "required": ["a"],
            "properties": {
                "a": {"anyOf": [{"type": "string"}, {"type": "null"}]},
                "b": {"writeOnly": true},
                "c": {"minimum": 1, "exclusiveMinimum": true},
            },
        });
        assert_eq!(to_json_schema(&given), expected);
    }
}
