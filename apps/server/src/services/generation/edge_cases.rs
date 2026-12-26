use serde_json::{Map, Value, json};

use super::builder::{
    Baseline, NewCase, build_baseline, is_credential, make_case, rejected_status, success_status,
};
use super::context::EndpointContext;
use super::sampling::{
    MAX_GENERATED_LENGTH, Schema, add, bounds, flatten, is_nullable, property, required, sample,
    schema_type, smallest_step, string_of_length, subtract,
};
use crate::compat::{text, truthy};
use crate::models::{Level, TestType};
use crate::schemas::TestCaseSpec;

struct Variant {
    title: String,
    value: Value,
    accepted: bool,
}

fn invalid_format(format: &str) -> Option<&'static str> {
    Some(match format {
        "email" => "not-an-email",
        "uuid" => "not-a-uuid",
        "date" => "2025-13-45",
        "date-time" => "not-a-date-time",
        "uri" => "not a uri",
        "ipv4" => "999.999.999.999",
        _ => return None,
    })
}

fn variants(schema: &Schema, in_body: bool) -> Vec<Variant> {
    let mut found = Vec::new();
    let mut add_variant = |title: &str, value: Value, accepted: bool| {
        found.push(Variant {
            title: title.to_string(),
            value,
            accepted,
        });
    };
    let limit = |key: &str| schema.get(key).and_then(Value::as_u64);
    let kind = schema_type(schema);
    if schema.contains_key("enum") {
        add_variant("value outside the enum", json!("__not_an_option__"), false);
        return found;
    }
    match kind {
        Some("integer" | "number") => {
            add_variant("wrong type", json!("not-a-number"), false);
            let step = smallest_step(kind == Some("integer"));
            let (low, high) = bounds(schema);
            if let Some(low) = low {
                add_variant("below minimum", subtract(&low, &step), false);
                add_variant("at minimum", low, true);
            }
            if let Some(high) = high {
                add_variant("above maximum", add(&high, &step), false);
                add_variant("at maximum", high, true);
            }
        }
        Some("boolean") => add_variant("wrong type", json!("not-a-boolean"), false),
        Some("string") => {
            if in_body {
                add_variant("wrong type", json!(12345), false);
            }
            let format = schema
                .get("format")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if let Some(value) = invalid_format(format) {
                add_variant(&format!("invalid {format}"), json!(value), false);
                return found;
            }
            if schema.contains_key("pattern") {
                return found;
            }
            if let Some(low @ 1..=MAX_GENERATED_LENGTH) = limit("minLength") {
                let shorter = string_of_length(low - 1);
                add_variant("shorter than minLength", shorter.into(), false);
                add_variant("exactly minLength", string_of_length(low).into(), true);
            }
            if let Some(high @ ..MAX_GENERATED_LENGTH) = limit("maxLength") {
                add_variant(
                    "longer than maxLength",
                    string_of_length(high + 1).into(),
                    false,
                );
                add_variant("exactly maxLength", string_of_length(high).into(), true);
            }
        }
        Some("array") if in_body => {
            add_variant("wrong type", json!("not-an-array"), false);
            let item = sample(schema.get("items").unwrap_or(&Value::Null));
            let items = |count: u64| Value::from(vec![item.clone(); count as usize]);
            if let Some(low @ 1..=MAX_GENERATED_LENGTH) = limit("minItems") {
                add_variant("fewer than minItems", items(low - 1), false);
            }
            if let Some(high @ ..100) = limit("maxItems") {
                add_variant("more than maxItems", items(high + 1), false);
            }
        }
        Some("object") if in_body => add_variant("wrong type", json!("not-an-object"), false),
        _ => {}
    }
    found
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Missing,
    Invalid,
    Boundary,
}

struct Cases<'a> {
    baseline: Baseline<'a>,
    found: Vec<(Group, TestCaseSpec)>,
}

impl Cases<'_> {
    fn add(
        &mut self,
        group: Group,
        title: &str,
        also: &[u16],
        change: impl FnOnce(&mut Baseline<'_>),
    ) {
        let context = self.baseline.context;
        let mut changed = self.baseline.clone();
        change(&mut changed);
        let accepted = group == Group::Boundary;
        let expected = if accepted {
            success_status(context)
        } else {
            rejected_status(context, also)
        };
        let case = make_case(
            context,
            NewCase {
                title,
                description: None,
                test_type: TestType::EdgeCase,
                priority: if accepted { Level::Low } else { Level::Medium },
                request: changed.request(true),
                assertions: vec![expected],
            },
        );
        self.found.push((group, case));
    }

    fn add_variant(
        &mut self,
        title: &str,
        variant: Variant,
        also: &[u16],
        change: impl FnOnce(&mut Baseline<'_>, Value),
    ) {
        let group = if variant.accepted {
            Group::Boundary
        } else {
            Group::Invalid
        };
        let title = format!("{title}: {}", variant.title);
        self.add(group, &title, also, |baseline| {
            change(baseline, variant.value)
        });
    }
}

fn set_body(baseline: &mut Baseline<'_>, name: &str, value: Value) {
    if let Some(body) = baseline.body.as_object_mut() {
        body.insert(name.to_string(), value);
    }
}

pub fn edge_cases(context: &EndpointContext) -> Vec<TestCaseSpec> {
    let mut cases = Cases {
        baseline: build_baseline(context),
        found: Vec::new(),
    };
    for parameter in context.parameters() {
        parameter_cases(&mut cases, parameter);
    }
    if cases.baseline.body.is_object()
        && let Some(schema) = cases.baseline.body_schema.clone().filter(|s| !s.is_empty())
    {
        body_cases(&mut cases, &schema);
    }

    let has_body = cases
        .baseline
        .body_schema
        .as_ref()
        .is_some_and(|schema| !schema.is_empty());
    if has_body && !cases.baseline.headers.contains_key("Content-Type") {
        cases.add(Group::Invalid, "malformed JSON body", &[], |baseline| {
            baseline.body = "{\"unterminated\": ".into();
            baseline
                .headers
                .insert("Content-Type".into(), "application/json".into());
        });
    }
    cases.found.sort_by_key(|(group, _)| *group);
    cases.found.into_iter().map(|(_, case)| case).collect()
}

fn parameter_cases(cases: &mut Cases<'_>, parameter: &Value) {
    fn part<'b>(baseline: &'b mut Baseline<'_>, location: &str) -> &'b mut Map<String, Value> {
        match location {
            "path" => &mut baseline.path,
            "query" => &mut baseline.query,
            _ => &mut baseline.headers,
        }
    }

    let name = text(&parameter["name"]);
    let location = text(&parameter["in"]);
    let location = location.as_str();
    if !["path", "query", "header"].contains(&location)
        || name.eq_ignore_ascii_case("authorization")
    {
        return;
    }
    let in_path = location == "path";
    let also: &[u16] = if in_path { &[404] } else { &[] };
    let schema = flatten(&parameter["schema"]);
    let assign = |baseline: &mut Baseline<'_>, value: Value| {
        let value = if location == "header" {
            text(&value).into()
        } else {
            value
        };
        part(baseline, location).insert(name.clone(), value);
    };

    if truthy(&parameter["required"]) && !in_path {
        let title = format!("missing {location} parameter {name}");
        cases.add(Group::Missing, &title, &[], |baseline| {
            part(baseline, location).shift_remove(&name);
        });
    }
    for variant in variants(&schema, false) {
        if !in_path || variant.value != "" {
            cases.add_variant(&format!("{location} {name}"), variant, also, assign);
        }
    }
    if in_path {
        let absent = match schema.get("format") {
            Some(format) if format == "uuid" => json!("00000000-0000-0000-0000-000000000000"),
            _ => json!(999_999_999),
        };
        let title = format!("path {name}: resource does not exist");
        cases.add(Group::Missing, &title, also, |baseline| {
            assign(baseline, absent)
        });
    }
}

fn body_cases(cases: &mut Cases<'_>, schema: &Schema) {
    let is_login = cases.baseline.is_login();
    let is_form = cases.baseline.is_form();
    let refused: &[u16] = if is_login { &[401] } else { &[] };
    let properties: Vec<_> = super::sampling::properties(schema)
        .keys()
        .map(|name| (name.clone(), property(schema, name)))
        .filter(|(_, declared)| !declared.get("readOnly").is_some_and(truthy))
        .collect();
    let mut required = required(schema);
    required.retain(|name| properties.iter().any(|(known, _)| known == name));

    for name in &required {
        let title = format!("missing body field {name}");
        cases.add(Group::Missing, &title, refused, |baseline| {
            if let Some(body) = baseline.body.as_object_mut() {
                body.shift_remove(name);
            }
        });
        if !is_nullable(&property(schema, name)) && !is_form {
            cases.add(
                Group::Invalid,
                &format!("body {name}: null"),
                refused,
                |baseline| {
                    set_body(baseline, name, Value::Null);
                },
            );
        }
    }
    for (name, declared) in &properties {
        for variant in variants(declared, !is_form) {
            if variant.accepted && is_login && is_credential(name) {
                continue;
            }
            cases.add_variant(
                &format!("body {name}"),
                variant,
                refused,
                |baseline, value| {
                    set_body(baseline, name, value);
                },
            );
        }
    }
    if !required.is_empty() {
        cases.add(Group::Missing, "empty body object", refused, |baseline| {
            baseline.body = json!({});
        });
    }
    if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
        cases.add(Group::Invalid, "unexpected body field", &[], |baseline| {
            set_body(baseline, "unexpected_field", json!("x"));
        });
    }
}
