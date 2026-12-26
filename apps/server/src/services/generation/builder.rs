use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use super::context::EndpointContext;
use super::sampling::{Schema, declared_value, flatten, property, required, sample, schema_type};
use crate::compat::{quote, text, truthy};
use crate::models::{Level, Operator, Phase, TestType};
use crate::schemas::{AssertionSpec, Params, RequestTemplate, StepSpec, TestCaseSpec};

pub static PATH_PARAMETER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{([^{}]+)\}").unwrap());
static LOGIN_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:log|sign)[-_]?in|tokens?|sessions?|authenticate)$").unwrap()
});

pub fn is_credential(name: &str) -> bool {
    ["email", "username", "password"].contains(&name.to_lowercase().as_str())
}

pub fn variable_name(name: &str) -> String {
    let allowed = |c: char| c.is_ascii_alphanumeric() || "_.-".contains(c);
    let name: String = name
        .chars()
        .map(|c| if allowed(c) { c } else { '_' })
        .collect();
    let name = name.trim_start_matches(|c: char| ".-0123456789".contains(c));
    if name.is_empty() {
        "value".to_string()
    } else {
        name.to_string()
    }
}

pub fn placeholder(name: &str) -> String {
    format!("{{{{{}}}}}", variable_name(name))
}

#[derive(Clone)]
pub struct Baseline<'a> {
    pub context: &'a EndpointContext,
    pub path: Map<String, Value>,
    pub query: Map<String, Value>,
    pub headers: Map<String, Value>,
    pub body: Value,
    pub body_schema: Option<Schema>,
}

impl Baseline<'_> {
    pub fn is_form(&self) -> bool {
        let content_type = self.headers.get("Content-Type").and_then(Value::as_str);
        content_type.is_some_and(|kind| kind.contains("x-www-form-urlencoded"))
    }

    pub fn is_login(&self) -> bool {
        let operation = &self.context.operation;
        let last = operation
            .path
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default();
        let mut fields = self.body.as_object().into_iter().flat_map(Map::keys);
        operation.method == "POST"
            && LOGIN_PATH.is_match(last)
            && fields.any(|name| name.eq_ignore_ascii_case("password"))
    }

    pub fn request(&self, use_auth: bool) -> RequestTemplate {
        let operation = &self.context.operation;
        let path = PATH_PARAMETER.replace_all(&operation.path, |found: &regex::Captures<'_>| {
            let value = self
                .path
                .get(&found[1])
                .map_or_else(|| placeholder(&found[1]), text);
            if value.starts_with("{{") {
                value
            } else {
                quote(&value, "")
            }
        });
        RequestTemplate {
            method: operation.method.clone(),
            url: format!("{}{path}", self.context.path_prefix),
            headers: self.headers.clone(),
            params: Params(self.query.clone()),
            body: self.body.clone(),
            use_auth,
        }
    }
}

pub fn build_baseline(context: &EndpointContext) -> Baseline<'_> {
    let mut baseline = Baseline {
        context,
        path: Map::new(),
        query: Map::new(),
        headers: Map::new(),
        body: Value::Null,
        body_schema: None,
    };
    for parameter in context.parameters() {
        let name = text(&parameter["name"]);
        let schema = &parameter["schema"];
        match text(&parameter["in"]).as_str() {
            "path" => {
                let declared = declared_value(&flatten(schema)).cloned();
                let value = declared.unwrap_or_else(|| placeholder(&name).into());
                baseline.path.insert(name, value);
            }
            _ if !truthy(&parameter["required"]) => {}
            "query" => drop(baseline.query.insert(name, sample(schema))),
            "header" if !name.eq_ignore_ascii_case("authorization") => {
                baseline.headers.insert(name, text(&sample(schema)).into());
            }
            _ => {}
        }
    }

    if let Some(content) = context.body_content() {
        let json = content.get_key_value("application/json");
        if let Some((media, schema)) = json.or_else(|| content.iter().next()) {
            let is_form = media.contains("x-www-form-urlencoded");
            if media.contains("json") || is_form {
                baseline.body = sample(schema);
                baseline.body_schema = Some(flatten(schema));
            }
            if is_form {
                baseline
                    .headers
                    .insert("Content-Type".into(), media.as_str().into());
            }
        }
    }
    if baseline.is_login()
        && let Some(body) = baseline.body.as_object_mut()
    {
        for (name, value) in body.iter_mut().filter(|(name, _)| is_credential(name)) {
            *value = placeholder(&name.to_lowercase()).into();
        }
    }
    baseline
}

fn documented_statuses(context: &EndpointContext, class: char) -> BTreeSet<u16> {
    let statuses = context.operation.response_schema.keys();
    let exact = statuses.filter(|status| status.len() == 3 && status.starts_with(class));
    exact.filter_map(|status| status.parse().ok()).collect()
}

pub fn success_status(context: &EndpointContext) -> AssertionSpec {
    let codes = documented_statuses(context, '2');
    if codes.is_empty() {
        return status_assertion([200, 201, 204]);
    }
    status_assertion(codes)
}

pub fn status_assertion(codes: impl IntoIterator<Item = u16>) -> AssertionSpec {
    let codes: Vec<_> = codes.into_iter().collect();
    match codes[..] {
        [code] => AssertionSpec::new("status", Operator::Equals, code),
        _ => AssertionSpec::new("status", Operator::In, codes),
    }
}

pub fn rejected_status(context: &EndpointContext, extra: &[u16]) -> AssertionSpec {
    let mut codes = documented_statuses(context, '4');
    codes.retain(|code| ![401, 403, 404, 409, 429].contains(code));
    codes.extend([400, 422]);
    codes.extend(extra);
    status_assertion(codes)
}

pub fn body_assertions(context: &EndpointContext) -> Vec<AssertionSpec> {
    let schema = flatten(context.success_schema());
    let Some(kind @ ("object" | "array")) = schema_type(&schema) else {
        return Vec::new();
    };
    let mut assertions = vec![AssertionSpec::new("body", Operator::Type, kind)];
    for name in required(&schema).iter().take(10) {
        let field = format!("body[\"{name}\"]");
        assertions.push(AssertionSpec::new(
            field.clone(),
            Operator::Exists,
            Value::Null,
        ));
        let property = property(&schema, name);
        let nullable = property.get("nullable").is_some_and(truthy);
        if let (Some(kind), false) = (schema_type(&property), nullable) {
            assertions.push(AssertionSpec::new(field, Operator::Type, kind));
        }
    }
    assertions
}

pub struct NewCase<'a> {
    pub title: &'a str,
    pub description: Option<&'a str>,
    pub test_type: TestType,
    pub priority: Level,
    pub request: RequestTemplate,
    pub assertions: Vec<AssertionSpec>,
}

pub fn make_case(context: &EndpointContext, case: NewCase<'_>) -> TestCaseSpec {
    TestCaseSpec {
        api_id: context.api_id,
        name: format!("{}: {}", context.label(), case.title),
        description: case.description.map(str::to_string),
        test_type: case.test_type,
        priority: case.priority,
        phase: Phase::Test,
        steps: vec![StepSpec {
            name: context.label(),
            endpoint_id: Some(context.endpoint_id),
            request: case.request,
            extract: Map::new(),
            assertions: case.assertions,
            timeout_ms: None,
        }],
    }
}

pub fn happy_path_cases(context: &EndpointContext) -> Vec<TestCaseSpec> {
    let mut assertions = vec![success_status(context)];
    assertions.extend(body_assertions(context));
    vec![make_case(
        context,
        NewCase {
            title: "valid request succeeds",
            description: None,
            test_type: TestType::HappyPath,
            priority: Level::High,
            request: build_baseline(context).request(true),
            assertions,
        },
    )]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_variables() {
        assert_eq!(variable_name("user id"), "user_id");
        assert_eq!(variable_name("-1.x$"), "x_");
        assert_eq!(variable_name("12"), "value");
        assert_eq!(placeholder("id"), "{{id}}");
    }
}
