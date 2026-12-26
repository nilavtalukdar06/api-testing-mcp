use serde_json::{Map, Value, json};

use crate::compat::{get, head, length, truthy};

pub type Schema = Map<String, Value>;

const MAX_DEPTH: usize = 6;
pub const MAX_GENERATED_LENGTH: u64 = 10_000;

fn format_sample(format: &str) -> Option<&'static str> {
    Some(match format {
        "email" => "user@example.com",
        "uuid" => "3fa85f64-5717-4562-b3fc-2c963f66afa6",
        "date" => "2025-01-15",
        "date-time" => "2025-01-15T10:30:00Z",
        "uri" | "url" => "https://example.com/resource",
        "ipv4" => "192.0.2.1",
        "password" => "Passw0rd!2025",
        _ => return None,
    })
}

pub fn flatten(schema: &Value) -> Schema {
    let Some(schema) = schema.as_object() else {
        return Schema::new();
    };
    let parts = |key: &str| {
        schema
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    let own = schema
        .iter()
        .filter(|(key, _)| !["allOf", "oneOf", "anyOf"].contains(&key.as_str()));
    let mut result: Schema = own
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    for key in ["oneOf", "anyOf"] {
        let mut branches = parts(key).map(flatten);
        if let Some(branch) = branches.find(|b| b.get("type").is_none_or(|kind| kind != "null")) {
            merge(&mut result, branch);
        }
    }
    for part in parts("allOf") {
        merge(&mut result, flatten(part));
    }
    result
}

fn merge(into: &mut Schema, from: Schema) {
    for (key, value) in from {
        match (key.as_str(), into.get_mut(&key), value) {
            ("properties", Some(Value::Object(old)), Value::Object(new)) => old.extend(new),
            ("required", Some(Value::Array(old)), Value::Array(new)) => {
                for name in new {
                    if !old.contains(&name) {
                        old.push(name);
                    }
                }
            }
            (_, _, value) => drop(into.insert(key, value)),
        }
    }
}

pub fn properties(schema: &Schema) -> Schema {
    schema
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

pub fn required(schema: &Schema) -> Vec<String> {
    let names = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    names
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

pub fn property(schema: &Schema, name: &str) -> Schema {
    let found = schema
        .get("properties")
        .and_then(|properties| get(properties, name));
    found.map(flatten).unwrap_or_default()
}

pub fn schema_type(schema: &Schema) -> Option<&str> {
    match schema.get("type") {
        Some(Value::Array(kinds)) => {
            return kinds
                .iter()
                .filter_map(Value::as_str)
                .find(|kind| *kind != "null");
        }
        Some(Value::String(kind)) if !kind.is_empty() => return Some(kind),
        _ => {}
    }
    if schema.contains_key("properties") {
        return Some("object");
    }
    schema.contains_key("items").then_some("array")
}

pub fn is_nullable(schema: &Schema) -> bool {
    let kinds = schema.get("type").and_then(Value::as_array);
    schema.get("nullable").is_some_and(truthy)
        || kinds.is_some_and(|kinds| kinds.iter().any(|kind| kind == "null"))
}

pub fn declared_value(schema: &Schema) -> Option<&Value> {
    let single = ["const", "example", "default"]
        .iter()
        .find_map(|key| schema.get(*key));
    single.or_else(|| {
        let lists = ["examples", "enum"]
            .iter()
            .filter_map(|key| schema.get(*key)?.as_array());
        lists.filter_map(|values| values.first()).next()
    })
}

pub fn string_of_length(length: u64) -> String {
    "a".repeat(length as usize)
}

pub fn sample(schema: &Value) -> Value {
    sample_at(schema, 0)
}

fn sample_at(schema: &Value, depth: usize) -> Value {
    let schema = flatten(schema);
    if let Some(value) = declared_value(&schema) {
        return value.clone();
    }
    match schema_type(&schema) {
        Some("object") => {
            let properties = properties(&schema);
            let names = match required(&schema) {
                names if names.is_empty() => properties.keys().cloned().collect(),
                names => names,
            };
            if depth >= MAX_DEPTH {
                return json!({});
            }
            let writable = names
                .into_iter()
                .filter(|name| !property(&schema, name).get("readOnly").is_some_and(truthy));
            writable
                .map(|name| {
                    let value = sample_at(
                        &properties.get(&name).cloned().unwrap_or(json!({})),
                        depth + 1,
                    );
                    (name, value)
                })
                .collect()
        }
        Some("array") => {
            if depth >= MAX_DEPTH {
                return json!([]);
            }
            let least = schema.get("minItems").and_then(Value::as_u64).unwrap_or(1);
            let item = sample_at(schema.get("items").unwrap_or(&Value::Null), depth + 1);
            vec![item; least.clamp(1, 20) as usize].into()
        }
        Some("integer") => number(&schema, true),
        Some("number") => number(&schema, false),
        Some("boolean") => true.into(),
        _ => string(&schema),
    }
}

pub fn add(value: &Value, step: &Value) -> Value {
    match (value.as_i64(), step.as_i64()) {
        (Some(value), Some(step)) => value.saturating_add(step).into(),
        _ => (as_float(value) + as_float(step)).into(),
    }
}

pub fn subtract(value: &Value, step: &Value) -> Value {
    match (value.as_i64(), step.as_i64()) {
        (Some(value), Some(step)) => value.saturating_sub(step).into(),
        _ => (as_float(value) - as_float(step)).into(),
    }
}

fn as_float(value: &Value) -> f64 {
    value.as_f64().unwrap_or_default()
}

pub fn smallest_step(is_integer: bool) -> Value {
    if is_integer { json!(1) } else { json!(0.001) }
}

fn number(schema: &Schema, is_integer: bool) -> Value {
    let (low, high) = bounds(schema);
    let mut value = if is_integer { json!(1) } else { json!(1.5) };
    if let Some(low) = low.as_ref().filter(|low| as_float(&value) < as_float(low)) {
        value = low.clone();
    }
    if let Some(high) = high
        .as_ref()
        .filter(|high| as_float(&value) > as_float(high))
    {
        value = match &low {
            None => high.clone(),
            Some(low) => {
                let below = subtract(high, &if is_integer { json!(1) } else { json!(0.5) });
                if as_float(&below) > as_float(low) {
                    below
                } else {
                    low.clone()
                }
            }
        };
    }
    if is_integer && value.is_f64() {
        return (as_float(&value).trunc() as i64).into();
    }
    value
}

pub fn bounds(schema: &Schema) -> (Option<Value>, Option<Value>) {
    let step = smallest_step(schema_type(schema) == Some("integer"));
    let bound = |key: &str, exclusive: &str, inward: fn(&Value, &Value) -> Value| {
        let limit = schema.get(key).filter(|limit| limit.is_number()).cloned();
        match schema.get(exclusive) {
            Some(Value::Bool(true)) => limit.map(|limit| inward(&limit, &step)),
            Some(limit @ Value::Number(_)) => Some(inward(limit, &step)),
            _ => limit,
        }
    };
    (
        bound("minimum", "exclusiveMinimum", add),
        bound("maximum", "exclusiveMaximum", subtract),
    )
}

fn string(schema: &Schema) -> Value {
    let limit = |key: &str| schema.get(key).and_then(Value::as_u64);
    let format = schema
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut value = format_sample(format).unwrap_or("string").to_string();
    let least = limit("minLength").unwrap_or(0).min(MAX_GENERATED_LENGTH);
    let missing = least.saturating_sub(length(&value) as u64);
    value.push_str(&string_of_length(missing));
    match limit("maxLength") {
        Some(most) => head(&value, most as usize).into(),
        None => value.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_satisfy_their_schema() {
        for (schema, expected) in [
            (json!({"type": "integer", "minimum": 5}), json!(5)),
            (json!({"type": "integer", "maximum": 0}), json!(0)),
            (
                json!({"type": "integer", "minimum": -9, "maximum": 0}),
                json!(-1),
            ),
            (json!({"type": "integer", "exclusiveMinimum": 1}), json!(2)),
            (
                json!({"type": "integer", "minimum": 1, "exclusiveMinimum": true}),
                json!(2),
            ),
            (
                json!({"type": "number", "exclusiveMinimum": 2}),
                json!(2.001),
            ),
            (
                json!({"type": "number", "minimum": 0, "maximum": 1}),
                json!(0.5),
            ),
            (json!({"type": "string", "minLength": 8}), json!("stringaa")),
            (
                json!({"type": "string", "format": "email", "maxLength": 4}),
                json!("user"),
            ),
            (json!({"type": ["null", "boolean"]}), json!(true)),
            (
                json!({"type": "array", "minItems": 2, "items": {"type": "integer"}}),
                json!([1, 1]),
            ),
            (json!({"enum": ["b", "a"]}), json!("b")),
            (
                json!({"anyOf": [{"type": "null"}, {"type": "integer"}]}),
                json!(1),
            ),
            (json!({}), json!("string")),
            (
                json!({"allOf": [
                    {"type": "object", "required": ["a"], "properties": {"a": {"type": "integer"}}},
                    {"required": ["b"], "properties": {"b": {"default": null}, "c": {}}}
                ]}),
                json!({"a": 1, "b": null}),
            ),
            (
                json!({"properties": {"id": {"readOnly": true}, "n": {"type": "number"}}}),
                json!({"n": 1.5}),
            ),
        ] {
            assert_eq!(sample(&schema), expected, "{schema}");
        }
    }
}
