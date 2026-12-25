use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::compat::{dumps_sorted, get, text, unquote};

const HTTP_METHODS: [&str; 8] = [
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];
const MAX_REF_DEPTH: usize = 40;
const MAX_EXPANDED_NODES: i64 = 10_000;

#[derive(Clone, Debug)]
pub struct Operation {
    pub method: String,
    pub path: String,
    pub operation_id: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub deprecated: bool,
    pub tags: Vec<String>,
    pub security: Option<Vec<Value>>,
    pub request_schema: Value,
    pub response_schema: Map<String, Value>,
}

impl Operation {
    pub fn label(&self) -> String {
        format!("{} {}", self.method, self.path)
    }

    pub fn parameters(&self) -> &Value {
        &self.request_schema["parameters"]
    }

    pub fn body(&self) -> &Value {
        &self.request_schema["body"]
    }

    pub fn scheme_names(&self) -> impl Iterator<Item = &String> {
        let requirements = self.security.iter().flatten();
        requirements
            .filter_map(Value::as_object)
            .flat_map(Map::keys)
    }

    fn to_json(&self) -> Value {
        json!({
            "method": self.method,
            "path": self.path,
            "operation_id": self.operation_id,
            "summary": self.summary,
            "description": self.description,
            "deprecated": self.deprecated,
            "tags": self.tags,
            "security": self.security,
            "request_schema": self.request_schema,
            "response_schema": self.response_schema,
        })
    }
}

pub type Operations = IndexMap<(String, String), Operation>;

fn object(value: Option<&Value>) -> &Map<String, Value> {
    static EMPTY: std::sync::LazyLock<Map<String, Value>> = std::sync::LazyLock::new(Map::new);
    value.and_then(Value::as_object).unwrap_or(&EMPTY)
}

fn list(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}

fn is_true(value: Option<&Value>) -> bool {
    value == Some(&Value::Bool(true))
}

fn lookup<'a>(document: &'a Value, reference: &str) -> Option<&'a Value> {
    let mut node = document;
    for token in reference.strip_prefix("#/")?.split('/') {
        let token = unquote(token).replace("~1", "/").replace("~0", "~");
        node = match node {
            Value::Object(map) => map.get(&token)?,
            Value::Array(items) => items.get(token.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    (!node.is_null()).then_some(node)
}

fn deref<'a>(document: &'a Value, node: Option<&'a Value>) -> &'a Map<String, Value> {
    let mut seen = Vec::new();
    let mut node = node;
    while let Some(reference) = node.and_then(|n| get(n, "$ref")).and_then(Value::as_str) {
        let target = lookup(document, reference);
        if target.is_none() || seen.contains(&reference) {
            break;
        }
        seen.push(reference);
        node = target;
    }
    object(node)
}

pub fn resolve_refs(document: &Value, node: &Value) -> (Value, bool) {
    let mut resolver = Resolver {
        document,
        budget: MAX_EXPANDED_NODES,
        truncated: false,
    };
    let expanded = resolver.walk(node, &mut Vec::new());
    (expanded, resolver.truncated)
}

struct Resolver<'a> {
    document: &'a Value,
    budget: i64,
    truncated: bool,
}

impl<'a> Resolver<'a> {
    fn walk(&mut self, value: &'a Value, stack: &mut Vec<&'a str>) -> Value {
        self.budget -= 1;
        let map = match value {
            Value::Array(items) => {
                return items.iter().map(|item| self.walk(item, stack)).collect();
            }
            Value::Object(map) => map,
            _ => return value.clone(),
        };
        let Some(reference) = map.get("$ref").and_then(Value::as_str) else {
            return self.fields(map, stack);
        };
        if stack.contains(&reference) {
            return value.clone();
        }
        if self.budget <= 0 || stack.len() >= MAX_REF_DEPTH {
            self.truncated = true;
            return value.clone();
        }
        let Some(target) = lookup(self.document, reference) else {
            return value.clone();
        };
        stack.push(reference);
        let expanded = self.walk(target, stack);
        stack.pop();
        let Value::Object(siblings) = self.fields(map, stack) else {
            return expanded;
        };
        match expanded {
            Value::Object(mut expanded) => {
                expanded.extend(siblings);
                Value::Object(expanded)
            }
            other => other,
        }
    }

    fn fields(&mut self, map: &'a Map<String, Value>, stack: &mut Vec<&'a str>) -> Value {
        let is_reference = map.get("$ref").is_some_and(Value::is_string);
        map.iter()
            .filter(|(key, _)| !is_reference || *key != "$ref")
            .map(|(key, item)| (key.clone(), self.walk(item, stack)))
            .collect()
    }
}

pub fn extract_operations(document: &Value) -> Operations {
    let is_swagger = get(document, "swagger").is_some();
    let mut operations = Operations::new();
    for (path, raw_item) in object(get(document, "paths")) {
        if !path.starts_with('/') {
            continue;
        }
        let item = deref(document, Some(raw_item));
        for method in HTTP_METHODS {
            let Some(raw) = item.get(method).and_then(Value::as_object) else {
                continue;
            };
            let parameters = merge_parameters(document, item, raw);
            let (request_schema, response_schema) = if is_swagger {
                (
                    swagger_request(document, raw, &parameters),
                    swagger_responses(document, raw),
                )
            } else {
                (
                    openapi_request(document, raw, &parameters),
                    openapi_responses(document, raw),
                )
            };
            let security = raw.get("security").or_else(|| get(document, "security"));
            let method = method.to_uppercase();
            operations.insert(
                (method.clone(), path.clone()),
                Operation {
                    method,
                    path: path.clone(),
                    operation_id: string(raw.get("operationId")),
                    summary: string(raw.get("summary")),
                    description: string(raw.get("description")),
                    deprecated: is_true(raw.get("deprecated")),
                    tags: list(raw.get("tags"))
                        .iter()
                        .filter_map(|tag| string(Some(tag)))
                        .collect(),
                    security: security.and_then(Value::as_array).cloned(),
                    request_schema,
                    response_schema,
                },
            );
        }
    }
    operations
}

pub fn security_schemes(document: &Value) -> &Map<String, Value> {
    if get(document, "swagger").is_some() {
        return object(get(document, "securityDefinitions"));
    }
    object(get(document, "components").and_then(|components| get(components, "securitySchemes")))
}

pub fn operation_signature(document: &Value, operation: &Operation) -> String {
    let shown = operation.to_json();
    let mut referenced = Map::new();
    let mut pending = vec![&shown["request_schema"], &shown["response_schema"]];
    while let Some(node) = pending.pop() {
        match node {
            Value::Array(items) => pending.extend(items),
            Value::Object(map) => {
                if let Some(reference) = map.get("$ref").and_then(Value::as_str)
                    && !referenced.contains_key(reference)
                {
                    let target = lookup(document, reference);
                    referenced.insert(reference.to_string(), target.cloned().unwrap_or_default());
                    pending.extend(target);
                }
                pending.extend(map.values());
            }
            _ => {}
        }
    }
    dumps_sorted(&json!([shown, referenced]))
}

fn merge_parameters<'a>(
    document: &'a Value,
    path_item: &'a Map<String, Value>,
    operation: &'a Map<String, Value>,
) -> Vec<&'a Map<String, Value>> {
    let mut merged = IndexMap::new();
    let own = list(operation.get("parameters"));
    for raw in list(path_item.get("parameters")).iter().chain(own) {
        let parameter = deref(document, Some(raw));
        if let Some(name) = parameter.get("name") {
            merged.insert((text(name), location(parameter)), parameter);
        }
    }
    merged.into_values().collect()
}

fn location(parameter: &Map<String, Value>) -> String {
    text(parameter.get("in").unwrap_or(&Value::Null))
}

fn describe_parameter(parameter: &Map<String, Value>, schema: Value) -> Value {
    let location = location(parameter);
    json!({
        "name": text(&parameter["name"]),
        "required": location == "path" || is_true(parameter.get("required")),
        "in": location,
        "description": string(parameter.get("description")),
        "schema": schema,
    })
}

fn content(raw: Option<&Value>) -> Map<String, Value> {
    let schema = |body: &Value| get(body, "schema").cloned().unwrap_or_default();
    object(raw)
        .iter()
        .map(|(media, body)| (media.clone(), schema(body)))
        .collect()
}

fn openapi_request(
    document: &Value,
    operation: &Map<String, Value>,
    parameters: &[&Map<String, Value>],
) -> Value {
    let described: Vec<_> = parameters
        .iter()
        .map(|parameter| {
            let schema = parameter.get("schema").cloned().or_else(|| {
                content(parameter.get("content"))
                    .into_iter()
                    .next()
                    .map(|(_, schema)| schema)
            });
            describe_parameter(parameter, schema.unwrap_or_default())
        })
        .collect();
    let body = deref(document, operation.get("requestBody"));
    let body = (!body.is_empty()).then(|| {
        json!({"required": is_true(body.get("required")), "content": content(body.get("content"))})
    });
    json!({"parameters": described, "body": body})
}

fn openapi_responses(document: &Value, operation: &Map<String, Value>) -> Map<String, Value> {
    responses(document, operation, |response| {
        content(response.get("content"))
    })
}

fn responses<'a>(
    document: &'a Value,
    operation: &'a Map<String, Value>,
    content: impl Fn(&'a Map<String, Value>) -> Map<String, Value>,
) -> Map<String, Value> {
    object(operation.get("responses"))
        .iter()
        .filter(|(status, _)| !status.starts_with("x-"))
        .map(|(status, raw)| {
            let response = deref(document, Some(raw));
            let described = json!({
                "description": string(response.get("description")),
                "content": content(response),
            });
            (status.clone(), described)
        })
        .collect()
}

fn swagger_schema(parameter: &Map<String, Value>) -> Value {
    const NOT_SCHEMA: [&str; 6] = [
        "name",
        "in",
        "required",
        "description",
        "schema",
        "allowEmptyValue",
    ];
    parameter
        .iter()
        .filter(|(key, _)| !NOT_SCHEMA.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn media_types(document: &Value, operation: &Map<String, Value>, key: &str) -> Vec<String> {
    let declared = match list(operation.get(key)) {
        [] => list(get(document, key)),
        own => own,
    };
    if declared.is_empty() {
        return vec!["application/json".to_string()];
    }
    declared.iter().map(text).collect()
}

fn swagger_request(
    document: &Value,
    operation: &Map<String, Value>,
    parameters: &[&Map<String, Value>],
) -> Value {
    let mut body = Value::Null;
    let mut others = Vec::new();
    let mut form = Vec::new();
    for parameter in parameters {
        match parameter.get("in").and_then(Value::as_str) {
            Some("body") => {
                let schema = parameter.get("schema").cloned().unwrap_or_default();
                let content: Map<_, _> = media_types(document, operation, "consumes")
                    .into_iter()
                    .map(|media| (media, schema.clone()))
                    .collect();
                body = json!({"required": is_true(parameter.get("required")), "content": content});
            }
            Some("formData") => form.push(*parameter),
            _ => others.push(describe_parameter(parameter, swagger_schema(parameter))),
        }
    }

    if !form.is_empty() {
        let name = |parameter: &Map<String, Value>| text(&parameter["name"]);
        let required: Vec<_> = form
            .iter()
            .filter(|p| is_true(p.get("required")))
            .map(|p| name(p))
            .collect();
        let properties: Map<_, _> = form.iter().map(|p| (name(p), swagger_schema(p))).collect();
        let mut schema = json!({"type": "object", "properties": properties});
        if !required.is_empty() {
            schema["required"] = json!(required);
        }
        let has_file = form
            .iter()
            .any(|p| p.get("type").is_some_and(|kind| kind == "file"));
        let declared = media_types(document, operation, "consumes");
        let media = declared
            .into_iter()
            .find(|media| media.contains("form"))
            .unwrap_or_else(|| {
                let default = if has_file {
                    "multipart/form-data"
                } else {
                    "application/x-www-form-urlencoded"
                };
                default.to_string()
            });
        body = json!({"required": !required.is_empty(), "content": {media: schema}});
    }
    json!({"parameters": others, "body": body})
}

fn swagger_responses(document: &Value, operation: &Map<String, Value>) -> Map<String, Value> {
    responses(document, operation, |response| {
        match response.get("schema") {
            Some(schema) if !schema.is_null() => media_types(document, operation, "produces")
                .into_iter()
                .map(|media| (media, schema.clone()))
                .collect(),
            _ => Map::new(),
        }
    })
}
