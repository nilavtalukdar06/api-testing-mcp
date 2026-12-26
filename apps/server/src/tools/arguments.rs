use serde_json::{Map, Value};

use crate::error::Result;
use crate::{bail, compat};

pub fn check(schema: &Map<String, Value>, arguments: Value) -> Result<Value> {
    let mut checker = Checker {
        root: schema,
        strict: false,
        problems: Vec::new(),
    };
    let checked = checker.object(schema, arguments, "");
    if !checker.problems.is_empty() {
        bail!("Invalid arguments: {}", checker.problems.join("; "));
    }
    Ok(checked)
}

struct Checker<'a> {
    root: &'a Map<String, Value>,
    strict: bool,
    problems: Vec<String>,
}

impl<'a> Checker<'a> {
    fn problem(&mut self, path: &str, text: impl std::fmt::Display) {
        self.problems.push(format!("{path}: {text}"));
    }

    fn value(&mut self, schema: &'a Value, value: Value, path: &str) -> Value {
        let Some(schema) = schema.as_object() else {
            return value;
        };
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            let name = reference.rsplit('/').next().unwrap_or_default();
            let target = self
                .root
                .get("$defs")
                .and_then(|definitions| definitions.get(name));
            return target.map_or(Value::Null, |target| self.value(target, value, path));
        }
        if let Some(options) = schema.get("anyOf").and_then(Value::as_array) {
            return self.any_of(options, value, path);
        }
        match schema.get("type") {
            Some(Value::String(kind)) => self.typed(schema, kind, value, path),
            Some(Value::Array(kinds)) => {
                let nullable = kinds.iter().any(|kind| kind == "null");
                if nullable && value.is_null() {
                    return value;
                }
                let kind = kinds
                    .iter()
                    .filter_map(Value::as_str)
                    .find(|kind| *kind != "null");
                self.typed(schema, kind.unwrap_or("null"), value, path)
            }
            _ => value,
        }
    }

    fn any_of(&mut self, options: &'a [Value], value: Value, path: &str) -> Value {
        for strict in [true, false] {
            for option in options {
                let mut attempt = Checker {
                    root: self.root,
                    strict,
                    problems: Vec::new(),
                };
                let checked = attempt.value(option, value.clone(), path);
                if attempt.problems.is_empty() {
                    return checked;
                }
            }
        }
        let meant = options.iter().find(|option| {
            let kind = self
                .resolve(option)
                .and_then(|o| o.get("type"))
                .and_then(Value::as_str);
            kind == Some(kind_of(&value))
        });
        match meant {
            Some(option) => self.value(option, value, path),
            None => {
                let kinds: Vec<_> = options
                    .iter()
                    .filter_map(|option| self.resolve(option)?.get("type")?.as_str())
                    .collect();
                self.problem(
                    path,
                    format!("should be {}, not {}", kinds.join(" or "), kind_of(&value)),
                );
                value
            }
        }
    }

    fn resolve(&self, schema: &'a Value) -> Option<&'a Map<String, Value>> {
        match schema.get("$ref").and_then(Value::as_str) {
            Some(name) => self
                .root
                .get("$defs")?
                .get(name.rsplit('/').next()?)?
                .as_object(),
            None => schema.as_object(),
        }
    }

    fn typed(
        &mut self,
        schema: &'a Map<String, Value>,
        kind: &str,
        value: Value,
        path: &str,
    ) -> Value {
        let given = kind_of(&value);
        let value = if self.strict {
            value
        } else {
            convert(kind, value)
        };
        let matches = match kind {
            "integer" => value.is_i64() || value.is_u64(),
            "number" => value.is_number(),
            _ => kind_of(&value) == kind,
        };
        if !matches {
            let article = if kind.starts_with(['a', 'i', 'o']) {
                "an"
            } else {
                "a"
            };
            self.problem(path, format!("should be {article} {kind}, not {given}"));
            return value;
        }
        match &value {
            Value::Object(_) => return self.object(schema, value, path),
            Value::Array(_) => return self.array(schema, value, path),
            Value::Number(number) => self.limits(schema, number.as_f64().unwrap_or(0.0), path),
            Value::String(text) => self.text(schema, text, path),
            _ => {}
        }
        value
    }

    fn limits(&mut self, schema: &Map<String, Value>, number: f64, path: &str) {
        let limit = |key: &str| schema.get(key).and_then(Value::as_f64);
        if let Some(least) = limit("minimum").filter(|least| number < *least) {
            self.problem(path, format!("should be at least {least}"));
        }
        if let Some(most) = limit("maximum").filter(|most| number > *most) {
            self.problem(path, format!("should be at most {most}"));
        }
        if let Some(least) = limit("exclusiveMinimum").filter(|least| number <= *least) {
            self.problem(path, format!("should be more than {least}"));
        }
    }

    fn text(&mut self, schema: &Map<String, Value>, text: &str, path: &str) {
        if let Some(options) = schema.get("enum").and_then(Value::as_array)
            && !options.iter().any(|option| option == text)
        {
            let options: Vec<_> = options.iter().map(compat::repr).collect();
            self.problem(path, format!("should be one of {}", options.join(", ")));
        }
        self.size(schema, "minLength", None, compat::length(text), path);
        if schema.get("format").is_some_and(|format| format == "uuid")
            && uuid::Uuid::parse_str(text).is_err()
        {
            self.problem(path, "should be a valid UUID");
        }
    }

    fn size(
        &mut self,
        schema: &Map<String, Value>,
        least: &str,
        most: Option<&str>,
        size: usize,
        path: &str,
    ) {
        let limit = |key: &str| schema.get(key).and_then(Value::as_u64);
        if limit(least).is_some_and(|least| (size as u64) < least) {
            self.problem(path, "should not be empty");
        }
        if let Some(most) = most.and_then(limit).filter(|most| size as u64 > *most) {
            self.problem(
                path,
                format!("should have at most {most} items, not {size}"),
            );
        }
    }

    fn array(&mut self, schema: &'a Map<String, Value>, value: Value, path: &str) -> Value {
        let Value::Array(items) = value else {
            return value;
        };
        self.size(schema, "minItems", Some("maxItems"), items.len(), path);
        let Some(item_schema) = schema.get("items") else {
            return Value::Array(items);
        };
        let checked = items
            .into_iter()
            .enumerate()
            .map(|(index, item)| self.value(item_schema, item, &format!("{path}.{index}")));
        Value::Array(checked.collect())
    }

    fn object(&mut self, schema: &'a Map<String, Value>, value: Value, path: &str) -> Value {
        let Value::Object(fields) = value else {
            return value;
        };
        let at = |name: &str| {
            if path.is_empty() {
                name.to_string()
            } else {
                format!("{path}.{name}")
            }
        };
        self.size(schema, "minProperties", None, fields.len(), path);
        for name in schema
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = name.as_str().unwrap_or_default();
            if !fields.contains_key(name) {
                self.problem(&at(name), "is required");
            }
        }
        let properties = schema.get("properties").and_then(Value::as_object);
        let others = schema.get("additionalProperties");
        let mut checked = Map::new();
        for (name, field) in fields {
            let path = at(&name);
            let known = properties.and_then(|properties| properties.get(&name));
            let field = match known.or(others) {
                Some(Value::Bool(false)) => {
                    self.problem(&path, "is not a known field");
                    field
                }
                Some(schema) => self.value(schema, field, &path),
                None => field,
            };
            checked.insert(name, field);
        }
        Value::Object(checked)
    }
}

fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn convert(kind: &str, value: Value) -> Value {
    let converted = match (kind, &value) {
        ("integer", Value::String(text)) => text.trim().parse::<i64>().ok().map(Value::from),
        ("integer", Value::Number(number)) if number.is_f64() => number
            .as_f64()
            .filter(|float| float.fract() == 0.0 && float.abs() < 9e15)
            .map(|float| Value::from(float as i64)),
        ("integer" | "number", Value::Bool(flag)) => Some(Value::from(i64::from(*flag))),
        ("number", Value::String(text)) => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|float| float.is_finite())
            .map(Value::from),
        ("boolean", Value::String(text)) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "t" | "yes" | "y" | "on" | "1" => Some(Value::Bool(true)),
            "false" | "f" | "no" | "n" | "off" | "0" => Some(Value::Bool(false)),
            _ => None,
        },
        ("boolean", Value::Number(number)) => match number.as_f64() {
            Some(1.0) => Some(Value::Bool(true)),
            Some(0.0) => Some(Value::Bool(false)),
            _ => None,
        },
        _ => None,
    };
    converted.unwrap_or(value)
}
