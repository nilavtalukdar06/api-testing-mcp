use std::cell::OnceCell;
use std::rc::Rc;

use indexmap::IndexMap;
use rusqlite::Connection;
use serde_json::{Map, Value};

use crate::compat::{get, quoted, squeeze, truthy};
use crate::db::{first, select};
use crate::error::Result;
use crate::models::{Endpoint, Id};
use crate::services::apis::get_api;
use crate::services::discovery::require_spec;
use crate::services::execution::auth::find_profile;
use crate::services::openapi::{Operation, extract_operations, resolve_refs, security_schemes};
use crate::services::validation::split_url;
use crate::{bail, tool_error};

pub struct EndpointContext {
    pub api_id: Id,
    pub endpoint_id: Id,
    document: Rc<Value>,
    pub operation: Operation,
    pub path_prefix: String,
    pub secured: bool,
    pub schemes: Vec<Value>,
    parameters: OnceCell<Value>,
    body: OnceCell<Value>,
    success_schema: OnceCell<Value>,
}

impl EndpointContext {
    pub fn label(&self) -> String {
        self.operation.label()
    }

    pub fn parameters(&self) -> &[Value] {
        let parameters = self
            .parameters
            .get_or_init(|| resolve_refs(&self.document, self.operation.parameters()).0);
        parameters.as_array().map_or(&[], Vec::as_slice)
    }

    pub fn body_content(&self) -> Option<&Map<String, Value>> {
        let body = self
            .body
            .get_or_init(|| resolve_refs(&self.document, self.operation.body()).0);
        body["content"]
            .as_object()
            .filter(|content| !content.is_empty())
    }

    pub fn success_schema(&self) -> &Value {
        self.success_schema.get_or_init(|| {
            let mut responses: Vec<_> = self.operation.response_schema.iter().collect();
            responses.sort_by_key(|(status, _)| *status);
            let success = responses
                .into_iter()
                .find(|(status, _)| status.starts_with('2'));
            let Some(content) = success.and_then(|(_, response)| response["content"].as_object())
            else {
                return Value::Null;
            };
            let schema = content
                .get("application/json")
                .filter(|schema| truthy(schema));
            let Some(schema) = schema.or_else(|| content.values().next()) else {
                return Value::Null;
            };
            match resolve_refs(&self.document, schema) {
                (expanded, false) => expanded,
                (_, true) => Value::Null,
            }
        })
    }
}

pub fn spec_base_path(document: &Value) -> String {
    let path = if get(document, "swagger").is_some() {
        get(document, "basePath")
            .and_then(Value::as_str)
            .unwrap_or_default()
    } else {
        let server = get(document, "servers").and_then(|servers| servers.get(0));
        let url = server
            .and_then(|server| get(server, "url"))
            .and_then(Value::as_str);
        match url.unwrap_or_default() {
            url if url.contains('{') => "",
            url => split_url(url).1,
        }
    };
    let path = path.trim_matches('/');
    if path.is_empty() {
        String::new()
    } else {
        format!("/{path}")
    }
}

pub fn load_contexts(db: &Connection, api_id: Id) -> Result<Vec<EndpointContext>> {
    let spec = require_spec(db, api_id)?;
    let api = get_api(db, api_id)?;
    let document = Rc::new(spec.spec_document);
    let mut operations = extract_operations(&document);
    let environment = api.active_environment(db)?;

    let base_url = environment.as_ref().map_or(&api.base_url, |e| &e.base_url);
    let mut prefix = spec_base_path(&document);
    if split_url(base_url)
        .1
        .trim_end_matches('/')
        .ends_with(&prefix)
    {
        prefix.clear();
    }

    let schemes = security_schemes(&document);
    let assume_secured = match &environment {
        Some(environment) if schemes.is_empty() => find_profile(db, environment.id)?.is_some(),
        _ => false,
    };

    let mut contexts = Vec::new();
    let endpoints: Vec<Endpoint> =
        select(db, "WHERE api_spec_id = ? ORDER BY path, method", [spec.id])?;
    for endpoint in endpoints {
        let key = (endpoint.method, endpoint.path);
        let Some(operation) = operations.shift_remove(&key) else {
            continue;
        };
        let requires_auth = operation.security.as_ref().is_some_and(|requirements| {
            let is_empty = |r: &Value| r.as_object().is_some_and(Map::is_empty);
            !requirements.is_empty() && !requirements.iter().any(is_empty)
        });
        contexts.push(EndpointContext {
            api_id,
            endpoint_id: endpoint.id,
            document: document.clone(),
            path_prefix: prefix.clone(),
            secured: assume_secured || requires_auth,
            schemes: operation
                .scheme_names()
                .filter_map(|name| schemes.get(name).cloned())
                .collect(),
            operation,
            parameters: OnceCell::new(),
            body: OnceCell::new(),
            success_schema: OnceCell::new(),
        });
    }
    Ok(contexts)
}

pub fn load_context(db: &Connection, endpoint_id: Id) -> Result<EndpointContext> {
    let endpoint: Endpoint = first(db, "WHERE id = ?", [endpoint_id])?
        .ok_or_else(|| tool_error!("No endpoint with id {endpoint_id}"))?;
    let api_id = db.query_row(
        "SELECT api_id FROM api_specs WHERE id = ?",
        [endpoint.api_spec_id],
        |row| row.get(0),
    )?;
    let label = format!("{} {}", endpoint.method, endpoint.path);
    let mut contexts = load_contexts(db, api_id)?.into_iter();
    contexts
        .find(|context| context.label() == label)
        .ok_or_else(|| tool_error!("{label} is no longer in the API's latest spec"))
}

pub fn select_contexts(
    contexts: Vec<EndpointContext>,
    selectors: &[String],
) -> Result<Vec<EndpointContext>> {
    let mut waiting: IndexMap<Id, EndpointContext> = contexts
        .into_iter()
        .map(|context| (context.endpoint_id, context))
        .collect();
    let mut selected: IndexMap<Id, EndpointContext> = IndexMap::new();
    for selector in selectors {
        let wanted = squeeze(selector).to_lowercase();
        let matches = |context: &EndpointContext| {
            context.endpoint_id.to_string() == wanted || context.label().to_lowercase() == wanted
        };
        let found = waiting
            .values()
            .find(|context| matches(context))
            .map(|c| c.endpoint_id);
        if let Some(id) = found {
            selected.extend(waiting.shift_remove(&id).map(|context| (id, context)));
        } else if !selected.values().any(matches) {
            bail!(
                "No endpoint {}; give an endpoint ID or 'METHOD /path'",
                quoted(selector)
            );
        }
    }
    Ok(selected.into_values().collect())
}
