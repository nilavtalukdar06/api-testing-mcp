use rusqlite::{Connection, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::apis::get_api;
use super::execution::auth::{fetch_oauth2_token, find_profile};
use super::execution::prepare::{RequestOptions, prepare_request};
use super::http::NetworkError;
use super::openapi::{Operations, extract_operations, operation_signature};
use super::spec_fetcher::{Signed, TIMEOUT, common_spec_urls};
use super::validation::require_http_url;
use crate::compat::{dumps_sorted, get, quoted, text};
use crate::db::{self, first};
use crate::error::Result;
use crate::models::{ApiSpec, AsJson, Id, Time};
use crate::schemas::{DiscoveryResult, EndpointChanges, RequestSpec};
use crate::tool_error;

pub fn latest_spec(db: &Connection, api_id: Id) -> Result<Option<ApiSpec>> {
    first(
        db,
        "WHERE api_id = ? ORDER BY discovered_at DESC LIMIT 1",
        [api_id],
    )
}

pub fn require_spec(db: &Connection, api_id: Id) -> Result<ApiSpec> {
    let api = get_api(db, api_id)?;
    latest_spec(db, api_id)?.ok_or_else(|| {
        tool_error!(
            "No spec discovered for API {}; run discover_api",
            quoted(&api.name)
        )
    })
}

pub fn discovery_urls(db: &Connection, api_id: Id, spec_url: Option<&str>) -> Result<Vec<String>> {
    let api = get_api(db, api_id)?;
    if let Some(url) = spec_url {
        return Ok(vec![require_http_url(url, "spec_url")?]);
    }
    let active = api.active_environment(db)?;
    if let Some(url) = api.spec_url.filter(|url| !url.is_empty()) {
        return Ok(vec![url]);
    }
    Ok(common_spec_urls(
        &active.map_or(api.base_url, |environment| environment.base_url),
    ))
}

pub fn sign_in(api_id: Id, url: &str) -> std::result::Result<Option<Signed>, NetworkError> {
    let prepared = db::read(|db| {
        let Some(environment) = get_api(db, api_id)?.active_environment(db)? else {
            return Ok(None);
        };
        if find_profile(db, environment.id)?.is_none() {
            return Ok(None);
        }
        let spec = RequestSpec {
            method: "GET".into(),
            url: url.into(),
            headers: None,
            params: None,
            body: Value::Null,
            api_id: Some(api_id),
            use_auth: true,
        };
        prepare_request(db, &spec, RequestOptions::default()).map(Some)
    });
    let Ok(Some(mut prepared)) = prepared else {
        return Ok(None);
    };
    if let Some(credentials) = &prepared.oauth2 {
        let token = fetch_oauth2_token(credentials, TIMEOUT)?;
        prepared.set_header("Authorization", format!("Bearer {token}"));
    }
    Ok(Some(Signed {
        url: prepared.url,
        headers: prepared.headers,
    }))
}

pub fn refresh_url(db: &Connection, api_id: Id) -> Result<String> {
    let spec = require_spec(db, api_id)?;
    let saved = get_api(db, api_id)?.spec_url.filter(|url| !url.is_empty());
    saved
        .or(spec.source_url)
        .ok_or_else(|| tool_error!("No spec URL saved; run discover_api with spec_url"))
}

pub fn store_spec(
    db: &Connection,
    api_id: Id,
    url: String,
    document: Value,
) -> Result<DiscoveryResult> {
    get_api(db, api_id)?;
    db.execute(
        "UPDATE apis SET spec_url = ?1, updated_at = CURRENT_TIMESTAMP
         WHERE id = ?2 AND spec_url IS NOT ?1",
        params![url, api_id],
    )?;
    let digest = Sha256::digest(dumps_sorted(&document));
    let content_hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    let info = get(&document, "info").cloned().unwrap_or_default();
    let operations = extract_operations(&document);

    let previous = latest_spec(db, api_id)?;
    let unchanged = previous
        .as_ref()
        .filter(|spec| spec.content_hash == content_hash);
    let changed = unchanged.is_none();
    let (spec_id, version, changes) = if let Some(spec) = unchanged {
        db.execute(
            "UPDATE api_specs SET source_url = ? WHERE id = ?",
            params![url, spec.id],
        )?;
        (spec.id, spec.version.clone(), None)
    } else {
        let id = Id::new();
        let version = get(&info, "version").map_or_else(|| "unknown".to_string(), text);
        db.execute(
            "INSERT INTO api_specs
             (id, api_id, version, source_url, spec_document, content_hash, discovered_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            params![
                id,
                api_id,
                version,
                url,
                AsJson(&document),
                content_hash,
                Time::now()
            ],
        )?;
        store_endpoints(db, id, &operations)?;
        let changes = previous.map(|spec| compare(&spec.spec_document, &document));
        (id, version, changes)
    };

    let format = if get(&document, "swagger").is_some() {
        "swagger"
    } else {
        "openapi"
    };
    Ok(DiscoveryResult {
        api_id,
        spec_id,
        spec_url: url,
        spec_format: format!("{format} {}", text(&document[format])),
        title: get(&info, "title").map(text),
        version,
        endpoint_count: operations.len(),
        changed,
        changes,
    })
}

fn store_endpoints(db: &Connection, spec_id: Id, operations: &Operations) -> Result<()> {
    let mut insert = db.prepare(
        "INSERT INTO endpoints (id, api_spec_id, method, path, operation_id, summary,
                                request_schema, response_schema, security_scheme, tags)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )?;
    for operation in operations.values() {
        insert.execute(params![
            Id::new(),
            spec_id,
            operation.method,
            operation.path,
            operation.operation_id,
            operation.summary,
            AsJson(&operation.request_schema),
            AsJson(&json!(operation.response_schema)),
            AsJson(&json!(operation.security)),
            AsJson(&json!(operation.tags)),
        ])?;
    }
    Ok(())
}

fn compare(old: &Value, new: &Value) -> EndpointChanges {
    let before = extract_operations(old);
    let after = extract_operations(new);
    let labels = |operations: &Operations, wanted: &dyn Fn(&(String, String)) -> bool| {
        let mut keys: Vec<_> = operations.keys().filter(|key| wanted(key)).collect();
        keys.sort_by_key(|(method, path)| (path, method));
        keys.iter()
            .map(|(method, path)| format!("{method} {path}"))
            .collect()
    };
    EndpointChanges {
        added: labels(&after, &|key| !before.contains_key(key)),
        removed: labels(&before, &|key| !after.contains_key(key)),
        modified: labels(&before, &|key| {
            after.get(key).is_some_and(|operation| {
                operation_signature(old, &before[key]) != operation_signature(new, operation)
            })
        }),
    }
}
