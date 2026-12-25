use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use regex::{Captures, Regex};
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::files::write_file;
use super::postman_scripts::test_script;
use crate::bail;
use crate::compat::{dumps, dumps_pretty, head, quote, quoted, text, urlencode_body};
use crate::error::Result;
use crate::models::{Environment, Id};
use crate::schemas::PostmanExport;
use crate::security::decrypt_value;
use crate::services::apis::get_api;
use crate::services::execution::Secrets;
use crate::services::execution::auth::{Credentials, find_profile, load_credentials};
use crate::services::execution::records::current_secrets;
use crate::services::execution::redaction::Redactor;
use crate::services::execution::templating::PLACEHOLDER;
use crate::services::runs::plan::plan_case;
use crate::services::suites::get_suite;

const SCHEMA: &str = "https://schema.getpostman.com/json/collection/v2.1.0/collection.json";

static QUOTED_TYPED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""\{\{\s*([A-Za-z_][A-Za-z0-9_.-]*)\s*\|\s*json\s*\}\}""#).unwrap()
});

fn map_strings(value: &Value, change: &mut dyn FnMut(&str) -> String) -> Value {
    match value {
        Value::String(text) => change(text).into(),
        Value::Array(items) => items.iter().map(|item| map_strings(item, change)).collect(),
        Value::Object(map) => map
            .iter()
            .map(|(key, item)| (key.clone(), map_strings(item, change)))
            .collect(),
        other => other.clone(),
    }
}

fn plain(text: &str) -> String {
    PLACEHOLDER
        .replace_all(text, |found: &Captures<'_>| {
            format!("{{{{{}}}}}", &found[1])
        })
        .into()
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Escape {
    Json,
    Url,
}

impl Escape {
    fn as_str(self) -> &'static str {
        match self {
            Escape::Json => "json",
            Escape::Url => "url",
        }
    }
}

#[derive(Default)]
struct Escaped(BTreeSet<(String, Escape)>);

impl Escaped {
    fn point(&mut self, value: &Value, escape: Escape) -> Value {
        map_strings(value, &mut |text| {
            if escape == Escape::Json && QUOTED_TYPED.is_match(&format!("\"{text}\"")) {
                return text.to_string();
            }
            let rename = |found: &Captures<'_>| {
                self.0.insert((found[1].to_string(), escape));
                format!("{{{{{}__{}}}}}", &found[1], escape.as_str())
            };
            PLACEHOLDER.replace_all(text, rename).into()
        })
    }

    fn script(&self) -> Option<Vec<String>> {
        if self.0.is_empty() {
            return None;
        }
        let used: Value = self
            .0
            .iter()
            .map(|(name, escape)| json!([name, escape.as_str()]))
            .collect();
        let script = format!(
            "for (const [name, kind] of {}) {{
    const value = pm.variables.get(name);
    if (value !== undefined) pm.variables.set(name + '__' + kind, kind === 'url'
        ? encodeURIComponent(value) : JSON.stringify(String(value)).slice(1, -1));
}}",
            dumps(&used)
        );
        Some(script.split('\n').map(str::to_string).collect())
    }
}

fn json_body(body: &Value, escaped: &mut Escaped) -> String {
    let text = dumps_pretty(&escaped.point(body, Escape::Json), false);
    plain(&QUOTED_TYPED.replace_all(&text, |found: &Captures<'_>| {
        format!("{{{{{}}}}}", &found[1])
    }))
}

fn encode(value: &Value) -> String {
    let text = match value {
        Value::Bool(flag) => flag.to_string(),
        other => text(other),
    };
    quote(&text, "{}|:,/@!$'()*;.-_~")
}

fn url(path: &str, params: Option<&Map<String, Value>>, escaped: &mut Escaped) -> String {
    let mut url = plain(path);
    if !url.contains("://") {
        url = format!("{{{{base_url}}}}/{}", url.trim_start_matches('/'));
    }
    let mut pairs = Vec::new();
    for (name, value) in params.into_iter().flatten() {
        let items = value
            .as_array()
            .map_or(std::slice::from_ref(value), Vec::as_slice);
        for item in items.iter().filter(|item| !item.is_null()) {
            let item = encode(&escaped.point(item, Escape::Url));
            pairs.push(format!("{}={item}", encode(&name.as_str().into())));
        }
    }
    if !pairs.is_empty() {
        url.push(if url.contains('?') { '&' } else { '?' });
        url.push_str(&pairs.join("&"));
    }
    url
}

enum AuthPlace {
    AuthorizationHeader,
    Key(String),
}

fn item(name: &str, request: &Value, script: Vec<String>, place: &AuthPlace) -> Value {
    let headers = request["headers"].as_object().into_iter().flatten();
    let mut headers: Vec<(String, String)> = headers
        .map(|(name, value)| (plain(name), plain(&text(value))))
        .collect();
    let params = request["params"].as_object();
    let body = &request["body"];
    let find = |wanted: &str| {
        let found = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(wanted));
        found.map(|(_, value)| value.clone())
    };

    let provides_own = match place {
        AuthPlace::AuthorizationHeader => find("authorization").is_some(),
        AuthPlace::Key(key) => {
            find(key).is_some() || params.is_some_and(|params| params.contains_key(key))
        }
    };
    let content_type = find("content-type").filter(|kind| !kind.is_empty());
    let is_form = content_type
        .as_ref()
        .is_some_and(|kind| kind.to_lowercase().contains("x-www-form-urlencoded"));

    let mut escaped = Escaped::default();
    let raw = match body {
        Value::Null => None,
        Value::String(text) => Some(json!({"mode": "raw", "raw": plain(text)})),
        Value::Object(_) if is_form => {
            let form = escaped.point(body, Escape::Url);
            let form = form.as_object().map(|form| urlencode_body(form, "{}"));
            Some(json!({"mode": "raw", "raw": form}))
        }
        body => {
            if content_type.is_none() {
                headers.push(("Content-Type".into(), "application/json".into()));
            }
            Some(json!({
                "mode": "raw",
                "raw": json_body(body, &mut escaped),
                "options": {"raw": {"language": "json"}},
            }))
        }
    };

    let headers = headers
        .into_iter()
        .map(|(name, value)| json!({"key": name, "value": value}));
    let mut payload = json!({
        "method": text(&request["method"]).to_uppercase(),
        "header": headers.collect::<Value>(),
    });
    if let Some(raw) = raw {
        payload["body"] = raw;
    }
    payload["url"] = url(&text(&request["url"]), params, &mut escaped).into();
    if request["use_auth"] == false || provides_own {
        payload["auth"] = json!({"type": "noauth"});
    }

    let event = |listen: &str, lines: Vec<String>| json!({"listen": listen, "script": {"type": "text/javascript", "exec": lines}});
    let mut events: Vec<_> = escaped
        .script()
        .map(|lines| event("prerequest", lines))
        .into_iter()
        .collect();
    events.push(event("test", script));
    json!({
        "name": name,
        "request": payload,
        "event": events,
        "protocolProfileBehavior": {"followRedirects": false, "disableBodyPruning": true},
    })
}

fn auth(
    db: &Connection,
    environment: Option<&Environment>,
    notes: &mut Vec<String>,
) -> Result<(Option<Value>, AuthPlace)> {
    let header = AuthPlace::AuthorizationHeader;
    let Some(environment) = environment else {
        return Ok((None, header));
    };
    let Some(profile) = find_profile(db, environment.id)? else {
        return Ok((None, header));
    };

    let reference = |value: &str, variable: &str| match PLACEHOLDER.is_match(value) {
        true => plain(value),
        false => format!("{{{{{variable}}}}}"),
    };
    let build = |kind: &str, values: &[(&str, &str)]| {
        let entries = values
            .iter()
            .map(|(key, value)| json!({"key": key, "value": value, "type": "string"}));
        Some(json!({"type": kind, kind: entries.collect::<Value>()}))
    };
    Ok(match load_credentials(&profile)? {
        Credentials::ApiKey {
            key,
            name,
            in_query,
        } => {
            let place = if in_query { "query" } else { "header" };
            let key = reference(&key, "api_key");
            let auth = build("apikey", &[("key", &name), ("value", &key), ("in", place)]);
            (auth, AuthPlace::Key(name))
        }
        Credentials::Basic { username, password } => {
            let username = reference(&username, "auth_username");
            let password = reference(&password, "auth_password");
            (
                build("basic", &[("username", &username), ("password", &password)]),
                header,
            )
        }
        Credentials::Bearer { token, prefix } => {
            let token = reference(&token, "auth_token");
            if prefix == "Bearer" {
                (build("bearer", &[("token", &token)]), header)
            } else {
                let value = format!("{prefix} {token}");
                let entries = [
                    ("key", "Authorization"),
                    ("value", value.trim()),
                    ("in", "header"),
                ];
                (build("apikey", &entries), header)
            }
        }
        Credentials::OAuth2(_) => {
            notes.push(
                "OAuth2 token fetching is not exported; set oauth_access_token yourself".into(),
            );
            (
                build("bearer", &[("token", "{{oauth_access_token}}")]),
                header,
            )
        }
    })
}

pub fn export_collection(db: &Connection, suite_id: Id) -> Result<PostmanExport> {
    let suite = get_suite(db, suite_id)?;
    let api = get_api(db, suite.api_id)?;
    let environment = api.active_environment(db)?;
    let mut notes = Vec::new();
    let (auth, place) = auth(db, environment.as_ref(), &mut notes)?;

    let mut folders = Vec::new();
    let mut extracted = HashSet::new();
    let mut request_count = 0;
    let mut has_workflow = false;
    let mut cases = suite.test_cases(db)?;
    cases.sort_by_key(|case| case.phase);
    for case in cases.into_iter().filter(|case| case.is_enabled) {
        let planned = plan_case(db, &case)?;
        let mut items = Vec::new();
        for (step, record) in planned.steps.iter().zip(case.steps(db)?) {
            let script = test_script(&step.assertions, &step.extract)?;
            items.push(item(&record.name, &step.request, script, &place));
            extracted.extend(step.extract.keys().cloned());
        }
        request_count += items.len();
        has_workflow |= items.len() > 1;
        folders.push(json!({
            "name": case.name,
            "description": case.description.unwrap_or_default(),
            "item": items,
        }));
    }
    if folders.is_empty() {
        bail!("Suite {} has no enabled test cases", quoted(&suite.name));
    }

    let mut collection = json!({
        "info": {
            "name": suite.name,
            "description": format!("Test suite for {}", api.name),
            "schema": SCHEMA,
        },
        "item": folders,
    });
    if let Some(auth) = auth {
        collection["auth"] = auth;
    }

    let mut secrets = Secrets::new();
    for environment in api.environments(db)? {
        secrets.extend(current_secrets(db, &environment)?);
    }
    let mut collection = Redactor::new(&secrets).value(&collection);

    let mut values = HashMap::new();
    if let Some(environment) = &environment {
        for variable in environment
            .variables(db)?
            .into_iter()
            .filter(|v| !v.is_secret)
        {
            values.insert(variable.key, decrypt_value(&variable.value_encrypted)?);
        }
    }
    let base_url = environment.map_or(api.base_url, |environment| environment.base_url);
    let mut variables = vec![("base_url".to_string(), base_url)];
    for found in PLACEHOLDER.captures_iter(&dumps(&collection)) {
        let name = &found[1];
        let name = name
            .strip_suffix("__url")
            .or(name.strip_suffix("__json"))
            .unwrap_or(name);
        if !variables.iter().any(|(known, _)| known == name) {
            let value = values.get(name).cloned().unwrap_or_default();
            variables.push((name.to_string(), value));
        }
    }
    let declared = variables
        .iter()
        .map(|(name, value)| json!({"key": name, "value": value}));
    collection["variable"] = declared.collect();
    if has_workflow {
        notes.push("Postman runs later steps of a case even after one fails".into());
    }

    let file = write_file(
        &format!(
            "{}-{}.postman_collection.json",
            slug(&suite.name),
            &suite.id.to_string()[..8]
        ),
        &dumps_pretty(&collection, false),
    )?;
    Ok(PostmanExport {
        file,
        suite_id: suite.id,
        request_count,
        variables_to_set: variables
            .into_iter()
            .filter(|(name, value)| value.is_empty() && !extracted.contains(name))
            .map(|(name, _)| name)
            .collect(),
        notes,
    })
}

fn slug(name: &str) -> String {
    let name = name.to_lowercase();
    let words = name.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    match head(&words.join("-"), 50) {
        "" => "suite".to_string(),
        slug => slug.to_string(),
    }
}
