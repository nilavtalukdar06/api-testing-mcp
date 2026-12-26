use std::sync::LazyLock;

use regex::Regex;
use rusqlite::Connection;
use serde_json::{Map, Value};
use url::Url;

use super::auth::{Credentials, OAuth2, basic_header, find_profile, resolve_credentials};
use super::templating::{substitute, substitute_text};
use super::{Secrets, Variables};
use crate::compat::{dumps, quoted, text, urlencode, urlencode_body};
use crate::error::Result;
use crate::models::{Environment, Id};
use crate::schemas::RequestSpec;
use crate::security::decrypt_value;
use crate::services::apis::get_api;
use crate::services::validation::origin;
use crate::{bail, tool_error};

static ABSOLUTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]*://").unwrap());

pub struct PreparedRequest {
    pub api_id: Option<Id>,
    pub environment_id: Option<Id>,
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub content: Option<Vec<u8>>,
    pub body: Value,
    pub oauth2: Option<OAuth2>,
    pub secrets: Secrets,
    pub sensitive_headers: Vec<String>,
}

impl PreparedRequest {
    fn has_header(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|(other, _)| other.eq_ignore_ascii_case(name))
    }

    pub fn set_header(&mut self, name: &str, value: String) {
        match self.headers.iter_mut().find(|(other, _)| other == name) {
            Some(header) => header.1 = value,
            None => self.headers.push((name.to_string(), value)),
        }
    }

    pub fn header_pairs(&self) -> impl Iterator<Item = (&String, String)> {
        self.headers
            .iter()
            .map(|(name, value)| (name, value.clone()))
    }
}

#[derive(Default)]
pub struct RequestOptions<'a> {
    pub environment: Option<Environment>,
    pub overrides: Option<&'a Variables>,
}

pub fn environment_variables(
    db: &Connection,
    environment: &Environment,
) -> Result<(Variables, Secrets)> {
    let mut values = Variables::new();
    let mut secrets = Secrets::new();
    for variable in environment.variables(db)? {
        let value = decrypt_value(&variable.value_encrypted)?;
        if variable.is_secret {
            secrets.insert(value.clone());
        }
        values.insert(variable.key, value);
    }
    Ok((values, secrets))
}

fn plain(value: &Value) -> String {
    match value {
        Value::Bool(flag) => flag.to_string(),
        other => text(other),
    }
}

fn add_query(url: &str, params: &[(String, String)]) -> String {
    if params.is_empty() {
        return url.to_string();
    }
    let url = url.split('#').next().unwrap_or_default();
    let separator = if url.contains('?') { '&' } else { '?' };
    format!("{url}{separator}{}", urlencode(params, ""))
}

fn parse_url(url: &str) -> Result<Url> {
    if url.chars().any(|c| c.is_ascii_control()) {
        bail!("Invalid URL: it contains a non-printable character");
    }
    let wrong_kind = || tool_error!("url must be an absolute http(s) URL, or relative with api_id");
    let parsed = Url::parse(url).map_err(|error| match error {
        url::ParseError::RelativeUrlWithoutBase | url::ParseError::EmptyHost => wrong_kind(),
        error => tool_error!("Invalid URL: {error}"),
    })?;
    if !matches!(parsed.scheme(), "http" | "https") || !ABSOLUTE.is_match(url) {
        return Err(wrong_kind());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        bail!("url must not contain credentials; use configure_auth");
    }
    Ok(parsed)
}

pub fn prepare_request(
    db: &Connection,
    spec: &RequestSpec,
    options: RequestOptions<'_>,
) -> Result<PreparedRequest> {
    let method = spec.method.trim().to_uppercase();
    if method.is_empty() || !method.chars().all(|c| c.is_ascii_uppercase()) {
        bail!("Invalid HTTP method {}", quoted(&spec.method));
    }

    let mut url = spec.url.trim().to_string();
    let mut headers = Value::from(spec.headers.clone().unwrap_or_default());
    let mut params = Value::from(spec.params.clone().unwrap_or_default().0);
    let mut body = spec.body.clone();
    let mut environment = None;
    let mut base_url = None;
    let mut variables = Variables::new();
    let mut secrets = Secrets::new();

    if let Some(api_id) = spec.api_id {
        let api = get_api(db, api_id)?;
        environment = match options.environment {
            Some(environment) => Some(environment),
            None => api.active_environment(db)?,
        };
        if let Some(environment) = &environment {
            (variables, secrets) = environment_variables(db, environment)?;
        }
        if let Some(overrides) = options.overrides {
            variables.extend(overrides.clone());
        }
        url = substitute_text(&url, &variables)?;
        headers = substitute(&headers, &variables)?;
        params = substitute(&params, &variables)?;
        body = substitute(&body, &variables)?;

        let base = environment
            .as_ref()
            .map_or(api.base_url, |e| e.base_url.clone());
        if !ABSOLUTE.is_match(&url) {
            url = format!("{base}/{}", url.trim_start_matches('/'));
        }
        base_url = Some(base);
    }
    url = add_query(&url, &query_pairs(params.as_object()));

    let target = parse_url(&url)?;
    if let Some(base_url) = base_url {
        let base = Url::parse(&base_url).map_err(|error| tool_error!("Invalid URL: {error}"))?;
        if origin(&target) != origin(&base) {
            bail!(
                "With api_id, the URL must be on {base_url}. Use a relative path, or omit api_id \
                 to call another server without auth or variables."
            );
        }
    }

    let headers = headers.as_object().into_iter().flatten();
    let mut prepared = PreparedRequest {
        api_id: spec.api_id,
        environment_id: environment.as_ref().map(|environment| environment.id),
        method,
        url,
        headers: headers
            .map(|(name, value)| (name.clone(), plain(value)))
            .collect(),
        content: None,
        body,
        oauth2: None,
        secrets,
        sensitive_headers: Vec::new(),
    };
    if let (true, Some(environment)) = (spec.use_auth, &environment) {
        apply_auth(db, environment, &variables, &mut prepared)?;
    }
    if !prepared.has_header("User-Agent") {
        prepared.set_header("User-Agent", "api-testing-mcp".into());
    }
    prepared.content = encode_body(&mut prepared)?;
    Ok(prepared)
}

fn query_pairs(params: Option<&Map<String, Value>>) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for (name, value) in params.into_iter().flatten() {
        let values = value
            .as_array()
            .map_or(std::slice::from_ref(value), Vec::as_slice);
        let given = values.iter().filter(|value| !value.is_null());
        pairs.extend(given.map(|value| (name.clone(), plain(value))));
    }
    pairs
}

fn encode_body(request: &mut PreparedRequest) -> Result<Option<Vec<u8>>> {
    match &request.body {
        Value::Null => return Ok(None),
        Value::String(text) => return Ok(Some(text.clone().into_bytes())),
        _ => {}
    }
    let mut headers = request.headers.iter();
    let content_type = headers
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.to_lowercase());
    match content_type {
        Some(kind) if kind.contains("x-www-form-urlencoded") => {
            let Some(fields) = request.body.as_object() else {
                bail!("A form body must be an object");
            };
            return Ok(Some(urlencode_body(fields, "").into_bytes()));
        }
        Some(_) => {}
        None => request.set_header("Content-Type", "application/json".into()),
    }
    Ok(Some(dumps(&request.body).into_bytes()))
}

fn apply_auth(
    db: &Connection,
    environment: &Environment,
    variables: &Variables,
    prepared: &mut PreparedRequest,
) -> Result<()> {
    let Some(profile) = find_profile(db, environment.id)? else {
        return Ok(());
    };
    let credentials = resolve_credentials(&profile, variables)?;
    prepared.secrets.extend(credentials.secrets());

    let has_authorization = prepared.has_header("Authorization");
    match credentials {
        Credentials::ApiKey {
            key,
            name,
            in_query: false,
        } => {
            if !prepared.has_header(&name) {
                prepared.set_header(&name, key);
            }
            prepared.sensitive_headers.push(name);
        }
        Credentials::ApiKey {
            key,
            name,
            in_query: true,
        } => {
            let url = prepared.url.split('#').next().unwrap_or_default();
            let query = url.split_once('?').map_or("", |(_, query)| query);
            if !url::form_urlencoded::parse(query.as_bytes()).any(|(other, _)| other == name) {
                prepared.url = add_query(&prepared.url, &[(name, key)]);
            }
        }
        _ if has_authorization => {}
        Credentials::Bearer { token, prefix } => {
            let value = format!("{prefix} {token}").trim().to_string();
            prepared.set_header("Authorization", value);
        }
        Credentials::Basic { username, password } => {
            let value = basic_header(&username, &password);
            prepared.secrets.insert(value["Basic ".len()..].to_string());
            prepared.set_header("Authorization", value);
        }
        Credentials::OAuth2(credentials) => prepared.oauth2 = Some(credentials),
    }
    Ok(())
}
