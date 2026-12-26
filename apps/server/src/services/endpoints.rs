use rusqlite::Connection;
use serde_json::{Map, Value};

use super::discovery::require_spec;
use super::openapi::{Operation, extract_operations, resolve_refs, security_schemes};
use crate::compat::{get, text, truthy};
use crate::db::select;
use crate::error::Result;
use crate::models::{Endpoint, Id};
use crate::schemas::{
    EndpointDetails, EndpointFilters, EndpointList, EndpointSchema, EndpointSummary, ParameterInfo,
    ResponseInfo,
};
use crate::{bail, tool_error};

pub fn list_endpoints(
    db: &Connection,
    api_id: Id,
    filters: EndpointFilters,
) -> Result<EndpointList> {
    let spec = require_spec(db, api_id)?;
    let endpoints: Vec<Endpoint> =
        select(db, "WHERE api_spec_id = ? ORDER BY path, method", [spec.id])?;
    let given = |filter: Option<String>| filter.filter(|text| !text.is_empty());
    let method = given(filters.method).map(|method| method.to_uppercase());
    let tag = given(filters.tag).map(|tag| tag.to_lowercase());
    let search = given(filters.search).map(|search| search.to_lowercase());

    let matches = |endpoint: &Endpoint| {
        let texts = [
            endpoint.path.as_str(),
            endpoint.summary.as_deref().unwrap_or_default(),
            endpoint.operation_id.as_deref().unwrap_or_default(),
        ];
        method
            .as_ref()
            .is_none_or(|method| endpoint.method == *method)
            && tag
                .as_ref()
                .is_none_or(|tag| tags(endpoint).iter().any(|own| own.to_lowercase() == *tag))
            && search
                .as_ref()
                .is_none_or(|search| texts.join(" ").to_lowercase().contains(search))
    };
    let found: Vec<_> = endpoints.into_iter().filter(matches).collect();
    Ok(EndpointList {
        total: found.len(),
        offset: filters.offset,
        endpoints: found
            .into_iter()
            .skip(filters.offset as usize)
            .take(filters.limit as usize)
            .map(|endpoint| EndpointSummary {
                endpoint_id: endpoint.id,
                tags: tags(&endpoint),
                method: endpoint.method,
                path: endpoint.path,
                operation_id: endpoint.operation_id,
                summary: endpoint.summary,
            })
            .collect(),
    })
}

fn tags(endpoint: &Endpoint) -> Vec<String> {
    endpoint
        .tags
        .as_array()
        .into_iter()
        .flatten()
        .map(text)
        .collect()
}

fn find(db: &Connection, api_id: Id, method: &str, path: &str) -> Result<(Id, Value, Operation)> {
    let spec = require_spec(db, api_id)?;
    let mut operations = extract_operations(&spec.spec_document);
    let method = method.trim().to_uppercase();
    let path = format!("/{}", path.trim().trim_start_matches('/'));
    let other_slash = match path.strip_suffix('/') {
        Some(_) => path.trim_end_matches('/').to_string(),
        None => format!("{path}/"),
    };
    for candidate in [path.clone(), other_slash] {
        if let Some(operation) = operations.shift_remove(&(method.clone(), candidate)) {
            return Ok((spec.id, spec.spec_document, operation));
        }
    }

    let labels: Vec<_> = operations.values().map(Operation::label).collect();
    let labels: Vec<_> = labels.iter().map(String::as_str).collect();
    let wanted = format!("{method} {path}");
    let close = similar::get_close_matches(wanted.as_str(), &labels, 3, 0.5);
    if close.is_empty() {
        bail!("No endpoint {wanted}.");
    }
    bail!("No endpoint {wanted}. Did you mean: {}?", close.join(", "))
}

fn type_name(document: &Value, schema: &Value) -> Option<String> {
    let resolved;
    let schema = if get(schema, "$ref").is_some() {
        resolved = resolve_refs(document, schema).0;
        &resolved
    } else {
        schema
    };
    get(schema, "type").filter(|kind| truthy(kind)).map(text)
}

pub fn inspect_endpoint(
    db: &Connection,
    api_id: Id,
    method: &str,
    path: &str,
) -> Result<EndpointDetails> {
    let (spec_id, document, operation) = find(db, api_id, method, path)?;
    let endpoint_id = db
        .query_row(
            "SELECT id FROM endpoints WHERE api_spec_id = ? AND method = ? AND path = ?",
            rusqlite::params![spec_id, operation.method, operation.path],
            |row| row.get(0),
        )
        .map_err(|_| tool_error!("The stored spec is incomplete; run discover_api again"))?;

    let schemes = security_schemes(&document);
    let used: Map<_, _> = operation
        .scheme_names()
        .filter_map(|name| Some((name.clone(), schemes.get(name)?.clone())))
        .collect();
    let media_types = |content: &Value| -> Vec<String> {
        content
            .as_object()
            .into_iter()
            .flat_map(Map::keys)
            .cloned()
            .collect()
    };
    let optional = |value: &Value| value.as_str().map(str::to_string);
    let body = operation.body();
    let parameters = operation.parameters().as_array().into_iter().flatten();
    Ok(EndpointDetails {
        endpoint_id,
        security_schemes: used,
        parameters: parameters
            .map(|parameter| ParameterInfo {
                name: text(&parameter["name"]),
                location: text(&parameter["in"]),
                required: truthy(&parameter["required"]),
                description: optional(&parameter["description"]),
                kind: type_name(&document, &parameter["schema"]),
            })
            .collect(),
        request_body_required: truthy(&body["required"]),
        request_content_types: media_types(&body["content"]),
        responses: operation
            .response_schema
            .iter()
            .map(|(status, response)| ResponseInfo {
                status: status.clone(),
                description: optional(&response["description"]),
                content_types: media_types(&response["content"]),
            })
            .collect(),
        method: operation.method,
        path: operation.path,
        operation_id: operation.operation_id,
        summary: operation.summary,
        description: operation.description,
        tags: operation.tags,
        deprecated: operation.deprecated,
        security: operation.security,
    })
}

pub fn get_api_schema(
    db: &Connection,
    api_id: Id,
    method: &str,
    path: &str,
) -> Result<EndpointSchema> {
    let (_, document, operation) = find(db, api_id, method, path)?;
    let mut truncated = false;
    let mut expand = |section: &Value| {
        let (expanded, cut) = resolve_refs(&document, section);
        truncated |= cut;
        expanded
    };
    let parameters = expand(operation.parameters());
    let request_body = expand(operation.body());
    let responses = operation
        .response_schema
        .iter()
        .map(|(status, response)| (status.clone(), expand(response)))
        .collect();
    Ok(EndpointSchema {
        method: operation.method,
        path: operation.path,
        parameters,
        request_body,
        responses,
        truncated,
    })
}
