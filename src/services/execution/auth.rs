use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use rusqlite::{Connection, params};
use serde_json::{Map, Value, json};

use super::templating::substitute;
use super::{Secrets, Variables};
use crate::compat::{dumps, repr, urlencode};
use crate::db::first;
use crate::error::Result;
use crate::models::{AsJson, AuthProfile, AuthType, Environment, Id};
use crate::security::{decrypt_value, encrypt_value};
use crate::server::network;
use crate::services::http::{NetworkError, client, header_map, read_body};
use crate::services::validation::require_http_url;
use crate::{bail, tool_error};

const MAX_TOKEN_RESPONSE: usize = 1024 * 1024;

pub enum Credentials {
    Bearer {
        token: String,
        prefix: String,
    },
    ApiKey {
        key: String,
        name: String,
        in_query: bool,
    },
    Basic {
        username: String,
        password: String,
    },
    OAuth2(OAuth2),
}

pub struct OAuth2 {
    token_url: String,
    client_id: String,
    client_secret: String,
    scope: Option<String>,
    in_body: bool,
}

enum Field {
    Required,
    Default(&'static str),
    Optional,
    OneOf(&'static [&'static str]),
}

fn fields(auth_type: AuthType) -> &'static [(&'static str, Field)] {
    use Field::*;
    match auth_type {
        AuthType::Bearer => &[("token", Required), ("prefix", Default("Bearer"))],
        AuthType::ApiKey => &[
            ("key", Required),
            ("name", Default("X-API-Key")),
            ("in", OneOf(&["header", "query"])),
        ],
        AuthType::Basic => &[("username", Required), ("password", Required)],
        AuthType::OAuth2 => &[
            ("token_url", Required),
            ("client_id", Required),
            ("client_secret", Required),
            ("scope", Optional),
            ("client_auth", OneOf(&["basic", "body"])),
        ],
    }
}

fn complete(auth_type: AuthType, given: &Map<String, Value>) -> Result<Map<String, Value>> {
    let mut problems = Vec::new();
    let mut completed = Map::new();
    let fields = fields(auth_type);
    for (name, field) in fields {
        let default = match field {
            Field::Required => None,
            Field::Default(text) => Some(json!(text)),
            Field::Optional => Some(Value::Null),
            Field::OneOf(options) => Some(json!(options[0])),
        };
        let Some(value) = given.get(*name).cloned().or(default) else {
            problems.push(format!("{name}: Field required"));
            continue;
        };
        let valid = match field {
            Field::OneOf(options) => options.iter().any(|option| value == *option),
            Field::Optional => value.is_null() || value.is_string(),
            _ => value.is_string(),
        };
        if !valid {
            let expected = match field {
                Field::OneOf(options) => {
                    let options: Vec<_> = options.iter().map(|o| repr(&json!(o))).collect();
                    options.join(" or ")
                }
                _ => "a valid string".to_string(),
            };
            problems.push(format!("{name}: Input should be {expected}"));
        }
        completed.insert(name.to_string(), value);
    }
    let unknown = given
        .keys()
        .filter(|name| !fields.iter().any(|(known, _)| known == name));
    problems.extend(unknown.map(|name| format!("{name}: Extra inputs are not permitted")));
    if !problems.is_empty() {
        bail!("Invalid {auth_type} credentials: {}", problems.join("; "));
    }
    if let Some(url) = completed.get("token_url").and_then(Value::as_str) {
        require_http_url(url, "token_url")?;
    }
    Ok(completed)
}

impl Credentials {
    fn parse(auth_type: AuthType, given: &Map<String, Value>) -> Result<Self> {
        let completed = complete(auth_type, given)?;
        let optional = |name: &str| completed[name].as_str().map(str::to_string);
        let text = |name: &str| optional(name).unwrap_or_default();
        Ok(match auth_type {
            AuthType::Bearer => Credentials::Bearer {
                token: text("token"),
                prefix: text("prefix"),
            },
            AuthType::ApiKey => Credentials::ApiKey {
                key: text("key"),
                name: text("name"),
                in_query: text("in") == "query",
            },
            AuthType::Basic => Credentials::Basic {
                username: text("username"),
                password: text("password"),
            },
            AuthType::OAuth2 => Credentials::OAuth2(OAuth2 {
                token_url: text("token_url"),
                client_id: text("client_id"),
                client_secret: text("client_secret"),
                scope: optional("scope").filter(|scope| !scope.is_empty()),
                in_body: text("client_auth") == "body",
            }),
        })
    }

    pub fn secrets(&self) -> Secrets {
        let secret = match self {
            Credentials::Bearer { token, .. } => token,
            Credentials::ApiKey { key, .. } => key,
            Credentials::Basic { password, .. } => password,
            Credentials::OAuth2(credentials) => &credentials.client_secret,
        };
        Secrets::from([secret.clone()])
    }
}

pub fn find_profile(db: &Connection, environment_id: Id) -> Result<Option<AuthProfile>> {
    first(db, "WHERE environment_id = ?", [environment_id])
}

pub fn save_profile(
    db: &Connection,
    environment: &Environment,
    auth: Option<(AuthType, &Map<String, Value>)>,
) -> Result<()> {
    let completed = match auth {
        Some((kind, given)) => Some((kind, complete(kind, given)?)),
        None => None,
    };
    db.execute(
        "DELETE FROM auth_profiles WHERE environment_id = ?",
        [environment.id],
    )?;
    if let Some((auth_type, credentials)) = completed {
        let encrypted = encrypt_value(&dumps(&credentials.into()))?;
        db.execute(
            "INSERT INTO auth_profiles (id, api_id, environment_id, name, auth_type, configuration)
             VALUES (?, ?, ?, ?, ?, ?)",
            params![
                Id::new(),
                environment.api_id,
                environment.id,
                auth_type,
                auth_type,
                AsJson(&json!({"encrypted": encrypted})),
            ],
        )?;
    }
    Ok(())
}

fn stored(profile: &AuthProfile) -> Result<Value> {
    let encrypted = profile.configuration["encrypted"]
        .as_str()
        .unwrap_or_default();
    Ok(serde_json::from_str(&decrypt_value(encrypted)?)?)
}

fn parse_value(profile: &AuthProfile, value: &Value) -> Result<Credentials> {
    let empty = Map::new();
    Credentials::parse(profile.auth_type, value.as_object().unwrap_or(&empty))
}

pub fn load_credentials(profile: &AuthProfile) -> Result<Credentials> {
    parse_value(profile, &stored(profile)?)
}

pub fn resolve_credentials(profile: &AuthProfile, variables: &Variables) -> Result<Credentials> {
    let resolved = substitute(&stored(profile)?, variables).map_err(|error| {
        tool_error!("Auth configuration: {error}. Set it, or pass use_auth=false.")
    })?;
    parse_value(profile, &resolved)
}

pub fn basic_header(username: &str, password: &str) -> String {
    format!(
        "Basic {}",
        BASE64_STANDARD.encode(format!("{username}:{password}"))
    )
}

type Tokens = HashMap<[String; 4], (String, Instant)>;

static TOKENS: Mutex<Option<Tokens>> = Mutex::new(None);

pub fn fetch_oauth2_token(
    credentials: &OAuth2,
    timeout: Duration,
) -> std::result::Result<String, NetworkError> {
    let key = [
        credentials.token_url.clone(),
        credentials.client_id.clone(),
        credentials.client_secret.clone(),
        credentials.scope.clone().unwrap_or_default(),
    ];
    let mut tokens = TOKENS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let tokens = tokens.get_or_insert_default();
    if let Some((token, expires_at)) = tokens.get(&key)
        && Instant::now() < *expires_at
    {
        return Ok(token.clone());
    }

    let mut form = vec![("grant_type", "client_credentials")];
    form.extend(credentials.scope.as_deref().map(|scope| ("scope", scope)));
    let mut headers = vec![
        ("Accept", "application/json"),
        ("Content-Type", "application/x-www-form-urlencoded"),
    ];
    let basic = basic_header(&credentials.client_id, &credentials.client_secret);
    if credentials.in_body {
        form.push(("client_id", &credentials.client_id));
        form.push(("client_secret", &credentials.client_secret));
    } else {
        headers.push(("Authorization", &basic));
    }
    let form: Vec<_> = form
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let request = client(timeout, 0)?
        .post(&credentials.token_url)
        .headers(header_map(headers)?)
        .body(urlencode(&form, ""));

    let body = network().block_on(async {
        let response = request.send().await?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            return Err(NetworkError::unusable(format!(
                "OAuth2 token request: HTTP {status}"
            )));
        }
        Ok(
            read_body(response, MAX_TOKEN_RESPONSE, Some(Instant::now() + timeout))
                .await?
                .0,
        )
    })?;
    let body: Value = serde_json::from_slice(&body)
        .map_err(|_| NetworkError::unusable("OAuth2 token response is not JSON"))?;
    let Some(token) = body.get("access_token").and_then(Value::as_str) else {
        return Err(NetworkError::unusable(
            "OAuth2 token response has no access_token",
        ));
    };
    if let Some(lifetime) = body.get("expires_in").and_then(Value::as_f64) {
        let lifetime = Duration::from_secs_f64((lifetime - 30.0).clamp(0.0, 31_536_000.0));
        tokens.insert(key, (token.to_string(), Instant::now() + lifetime));
    }
    Ok(token.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problems(auth_type: AuthType, given: Value) -> String {
        complete(auth_type, given.as_object().unwrap())
            .unwrap_err()
            .to_string()
    }

    #[test]
    fn problems_name_fields_but_never_values() {
        assert_eq!(
            problems(
                AuthType::Basic,
                json!({"username": "u", "pasword": "hunter2"})
            ),
            "Invalid basic credentials: password: Field required; pasword: Extra inputs are not \
             permitted"
        );
        assert_eq!(
            problems(AuthType::Bearer, json!({"token": 5})),
            "Invalid bearer credentials: token: Input should be a valid string"
        );
        assert_eq!(
            problems(AuthType::ApiKey, json!({"key": "k", "in": "body"})),
            "Invalid api_key credentials: in: Input should be 'header' or 'query'"
        );
    }

    #[test]
    fn defaults_are_filled_in() {
        let given = json!({"key": "k"});
        let completed = complete(AuthType::ApiKey, given.as_object().unwrap()).unwrap();
        assert_eq!(
            Value::from(completed),
            json!({"key": "k", "name": "X-API-Key", "in": "header"})
        );
    }
}
