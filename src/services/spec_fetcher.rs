use std::cell::Cell;
use std::fmt;
use std::time::Duration;

use reqwest::StatusCode;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

use super::http::{NetworkError, client, header_map, read_body};
use super::validation::split_url;
use crate::bail;
use crate::compat::{get, text};
use crate::error::Result;
use crate::server::network;

const COMMON_SPEC_PATHS: [&str; 7] = [
    "/openapi.json",
    "/openapi.yaml",
    "/swagger.json",
    "/v3/api-docs",
    "/v2/api-docs",
    "/swagger/v1/swagger.json",
    "/api-docs",
];
const MAX_SPEC_BYTES: usize = 20 * 1024 * 1024;
const MAX_SPEC_NODES: usize = 2_000_000;
const MAX_REDIRECTS: usize = 20;
pub const TIMEOUT: Duration = Duration::from_secs(20);

pub fn common_spec_urls(base_url: &str) -> Vec<String> {
    let (server, _) = split_url(base_url);
    let mut roots = vec![base_url, server];
    roots.dedup();
    let under = |root: &str| COMMON_SPEC_PATHS.map(|path| format!("{root}{path}"));
    roots.into_iter().flat_map(under).collect()
}

pub struct Signed {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

type Fetched<T> = std::result::Result<T, NetworkError>;

pub fn fetch_spec(
    urls: Vec<String>,
    authorize: impl Fn(&str) -> Fetched<Option<Signed>>,
) -> Result<(String, Value)> {
    let mut failures = Vec::new();
    for url in urls {
        match fetch(&url, &authorize).and_then(|body| parse(&body)) {
            Ok(document) => return Ok((url, document)),
            Err(error) if error.is_connect() => {
                bail!("Could not connect to {url}: {}", error.detail)
            }
            Err(error) => failures.push(format!("{url}: {}", error.detail)),
        }
    }
    bail!(
        "No OpenAPI/Swagger document found.\n{}",
        failures.join("\n")
    )
}

enum Download {
    Body(Vec<u8>),
    Refused(StatusCode),
}

fn fetch(url: &str, authorize: impl Fn(&str) -> Fetched<Option<Signed>>) -> Fetched<Vec<u8>> {
    let refusal = match download(url, &[], MAX_REDIRECTS)? {
        Download::Body(body) => return Ok(body),
        Download::Refused(status) => status.as_u16(),
    };
    let Some(signed) = authorize(url)? else {
        return Err(NetworkError::unusable(format!(
            "HTTP {refusal}; set credentials with configure_auth if this is on the API's own \
             server"
        )));
    };
    match download(&signed.url, &signed.headers, 0)? {
        Download::Body(body) => Ok(body),
        Download::Refused(status) => {
            Err(NetworkError::unusable(format!("HTTP {}", status.as_u16())))
        }
    }
}

fn download(url: &str, headers: &[(String, String)], redirects: usize) -> Fetched<Download> {
    let headers = headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .filter(|(name, _)| !name.eq_ignore_ascii_case("accept"))
        .chain([("Accept", "application/json, application/yaml, */*")]);
    let request = client(TIMEOUT, redirects)?
        .get(url)
        .headers(header_map(headers)?);
    network().block_on(async {
        let response = request.send().await?;
        let status = response.status();
        if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
            return Ok(Download::Refused(status));
        }
        if !status.is_success() {
            return Err(NetworkError::unusable(format!("HTTP {}", status.as_u16())));
        }
        let (body, truncated) = read_body(response, MAX_SPEC_BYTES, None).await?;
        if truncated {
            return Err(NetworkError::unusable(format!(
                "larger than {MAX_SPEC_BYTES} bytes"
            )));
        }
        Ok(Download::Body(body))
    })
}

fn parse(body: &[u8]) -> Fetched<Value> {
    let invalid = || NetworkError::unusable("not valid JSON or YAML");
    let text_body = std::str::from_utf8(body).map_err(|_| invalid())?;
    let text_body = text_body.strip_prefix('\u{feff}').unwrap_or(text_body);
    let document = match serde_json::from_str(text_body) {
        Ok(document) => document,
        Err(_) => parse_yaml(text_body).ok_or_else(invalid)?,
    };

    let field = |name: &str| get(&document, name).map(text).unwrap_or_default();
    if !field("openapi").starts_with("3.") && field("swagger") != "2.0" {
        return Err(NetworkError::unusable(
            "not an OpenAPI 3.x or Swagger 2.0 document",
        ));
    }
    if get(&document, "paths").is_some_and(|paths| !paths.is_object()) {
        return Err(NetworkError::unusable("'paths' must be an object"));
    }
    Ok(document)
}

fn parse_yaml(text: &str) -> Option<Value> {
    let options = serde_saphyr::options! {
        budget: serde_saphyr::budget! {
            max_events: 4 * MAX_SPEC_NODES,
            max_nodes: MAX_SPEC_NODES,
            max_depth: 200,
            enforce_alias_anchor_ratio: false,
        },
        alias_limits: serde_saphyr::alias_limits! {
            max_total_replayed_events: 2 * MAX_SPEC_NODES,
        },
        duplicate_keys: serde_saphyr::DuplicateKeyPolicy::LastWins,
        non_finite_float_policy: serde_saphyr::options::NonFiniteFloatPolicy::PassThrough,
        strict_booleans: true,
        with_snippet: false,
    };
    let budget = Cell::new(MAX_SPEC_NODES);
    serde_saphyr::with_deserializer_from_str_with_options(text, options, |yaml| {
        JsonData { budget: &budget }.deserialize(yaml)
    })
    .ok()
}

#[derive(Clone, Copy)]
struct JsonData<'a> {
    budget: &'a Cell<usize>,
}

impl<'de> DeserializeSeed<'de> for JsonData<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, from: D) -> std::result::Result<Value, D::Error> {
        let left = self.budget.get().checked_sub(1);
        self.budget
            .set(left.ok_or_else(|| serde::de::Error::custom("the document is too large"))?);
        from.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for JsonData<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any value")
    }
    fn visit_unit<E>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_none<E>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_some<D: Deserializer<'de>>(self, from: D) -> std::result::Result<Value, D::Error> {
        from.deserialize_any(self)
    }
    fn visit_bool<E>(self, value: bool) -> std::result::Result<Value, E> {
        Ok(value.into())
    }
    fn visit_i64<E>(self, value: i64) -> std::result::Result<Value, E> {
        Ok(value.into())
    }
    fn visit_u64<E>(self, value: u64) -> std::result::Result<Value, E> {
        Ok(value.into())
    }
    fn visit_i128<E>(self, value: i128) -> std::result::Result<Value, E> {
        Ok((value as f64).into())
    }
    fn visit_u128<E>(self, value: u128) -> std::result::Result<Value, E> {
        Ok((value as f64).into())
    }
    fn visit_f64<E>(self, value: f64) -> std::result::Result<Value, E> {
        if value.is_finite() {
            return Ok(value.into());
        }
        Ok(value.to_string().to_lowercase().into())
    }
    fn visit_str<E>(self, value: &str) -> std::result::Result<Value, E> {
        Ok(value.into())
    }
    fn visit_string<E>(self, value: String) -> std::result::Result<Value, E> {
        Ok(value.into())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(self)? {
            items.push(item);
        }
        Ok(items.into())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Value, A::Error> {
        let mut fields = Map::new();
        while let Some(key) = map.next_key_seed(self)? {
            fields.insert(text(&key), map.next_value_seed(self)?);
        }
        Ok(fields.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn yaml_becomes_json_data() {
        let yaml = "openapi: 3.0.0\ninfo: {version: 1.0, date: 2024-01-02}\npaths:\n  /a:\n    \
                    get:\n      deprecated: true\n      x: [no, y]\n      responses:\n        200: &ok\n          \
                    description: ok\n        '404': *ok\n        .inf: ~\n";
        let expected = json!({
            "openapi": "3.0.0",
            "info": {"version": 1.0, "date": "2024-01-02"},
            "paths": {"/a": {"get": {"deprecated": true, "x": ["no", "y"], "responses": {
                "200": {"description": "ok"}, "404": {"description": "ok"}, "inf": null
            }}}},
        });
        assert_eq!(parse(yaml.as_bytes()).unwrap(), expected);
    }

    #[test]
    fn alias_bombs_are_refused() {
        let mut yaml = String::from("openapi: 3.0.0\na0: &a0 [x,x,x,x,x,x,x,x,x,x]\n");
        for level in 1..9 {
            let alias = format!("*a{},", level - 1).repeat(10);
            yaml.push_str(&format!("a{level}: &a{level} [{alias}]\n"));
        }
        assert!(parse(yaml.as_bytes()).is_err());
    }

    #[test]
    fn other_documents_are_refused() {
        for body in [
            "<html><p>x</p></html>",
            "[]",
            "{\"openapi\": \"2.0\"}",
            "a: [",
            "{}",
        ] {
            assert!(parse(body.as_bytes()).is_err(), "{body}");
        }
        assert!(parse(br#"{"swagger": "2.0", "paths": []}"#).is_err());
        assert!(parse(b"\xef\xbb\xbf{\"swagger\": 2.0}").is_ok());
    }

    #[test]
    fn specs_are_looked_for_at_the_root_too() {
        assert_eq!(common_spec_urls("http://a.test").len(), 7);
        let urls = common_spec_urls("http://a.test/v1");
        assert_eq!(
            (urls.len(), urls[7].as_str()),
            (14, "http://a.test/openapi.json")
        );
    }
}
