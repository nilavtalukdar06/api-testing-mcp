use std::time::{Duration, Instant};

use chrono::{NaiveDateTime, Utc};
use encoding_rs::{Encoding, UTF_8};
use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE, HeaderMap, HeaderValue, SET_COOKIE};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::auth::fetch_oauth2_token;
use super::prepare::PreparedRequest;
use crate::server::network;
use crate::services::http::{NetworkError, client, header_map, read_body};

pub const TIMEOUT: Duration = Duration::from_secs(30);
const MAX_BODY_BYTES: usize = 1024 * 1024;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Response {
    pub headers: Map<String, Value>,
    pub cookies: Map<String, Value>,
    pub body: String,
    pub truncated: bool,
}

#[derive(Default)]
pub struct Outcome {
    pub status_code: Option<i64>,
    pub response: Response,
    pub duration_ms: Option<i64>,
    pub error: Option<String>,
}

pub fn send_request(prepared: &mut PreparedRequest, timeout: Duration) -> Outcome {
    let mut outcome = Outcome::default();
    if let Some(credentials) = &prepared.oauth2 {
        match fetch_oauth2_token(credentials, timeout) {
            Ok(token) => {
                prepared.set_header("Authorization", format!("Bearer {token}"));
                prepared.secrets.insert(token);
            }
            Err(error) => {
                outcome.error = Some(error.to_string());
                return outcome;
            }
        }
    }
    let started = Instant::now();
    if let Err(error) = network().block_on(exchange(prepared, timeout, &mut outcome)) {
        outcome.error = Some(error.to_string());
    }
    outcome.duration_ms = Some((started.elapsed().as_secs_f64() * 1000.0).round() as i64);
    outcome
}

async fn exchange(
    prepared: &PreparedRequest,
    timeout: Duration,
    outcome: &mut Outcome,
) -> Result<(), NetworkError> {
    let deadline = Instant::now() + timeout;
    let method = reqwest::Method::from_bytes(prepared.method.as_bytes())
        .map_err(|_| NetworkError::new("LocalProtocolError", "Illegal method"))?;
    let headers = prepared
        .headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()));
    let mut request = client(timeout, 0)?
        .request(method, &prepared.url)
        .headers(header_map(headers)?);
    if let Some(content) = prepared
        .content
        .as_ref()
        .filter(|content| !content.is_empty())
    {
        request = request.body(content.clone());
    } else if ["POST", "PUT", "PATCH"].contains(&prepared.method.as_str()) {
        request = request.header(CONTENT_LENGTH, 0);
    }

    let response = request.send().await?;
    outcome.status_code = Some(response.status().as_u16().into());
    outcome.response.headers = join_headers(response.headers());
    let host = response.url().host_str().unwrap_or_default().to_string();
    outcome.response.cookies = cookies(response.headers(), &host);
    let content_type = response.headers().get(CONTENT_TYPE).map(header_text);
    let (body, truncated) = read_body(response, MAX_BODY_BYTES, Some(deadline)).await?;
    outcome.response.truncated = truncated;
    outcome.response.body = decode(&body, content_type.as_deref());
    Ok(())
}

fn header_text(value: &HeaderValue) -> String {
    match std::str::from_utf8(value.as_bytes()) {
        Ok(text) => text.to_string(),
        Err(_) => value.as_bytes().iter().map(|byte| *byte as char).collect(),
    }
}

fn join_headers(headers: &HeaderMap) -> Map<String, Value> {
    let join = |name| {
        let values: Vec<_> = headers.get_all(name).iter().map(header_text).collect();
        values.join(", ")
    };
    headers
        .keys()
        .map(|name| (name.to_string(), join(name).into()))
        .collect()
}

fn cookies(headers: &HeaderMap, host: &str) -> Map<String, Value> {
    let mut cookies = Map::new();
    for header in headers.get_all(SET_COOKIE) {
        let header = header_text(header);
        let mut parts = header.split(';').map(|part| {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            (name.trim(), value.trim())
        });
        let Some((name, value)) = parts.next() else {
            continue;
        };
        let attributes: Vec<_> = parts.collect();
        let attribute = |wanted: &str| {
            let found = attributes
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(wanted));
            found.map(|(_, value)| value.trim_matches('"'))
        };

        let domain = attribute("domain")
            .unwrap_or_default()
            .trim_start_matches('.');
        let domain = domain.to_lowercase();
        let foreign =
            !domain.is_empty() && domain != host && !host.ends_with(&format!(".{domain}"));
        let expired = match attribute("max-age").and_then(|age| age.parse::<i64>().ok()) {
            Some(age) => age <= 0,
            None => attribute("expires").is_some_and(is_past),
        };
        if foreign || expired {
            cookies.shift_remove(name);
        } else {
            cookies.insert(name.to_string(), value.into());
        }
    }
    cookies
}

fn is_past(date: &str) -> bool {
    let date = date.replace('-', " ");
    let parsed = NaiveDateTime::parse_from_str(&date, "%a, %d %b %Y %H:%M:%S GMT");
    parsed.is_ok_and(|date| date <= Utc::now().naive_utc())
}

fn decode(body: &[u8], content_type: Option<&str>) -> String {
    let parameters = content_type.unwrap_or_default().split(';').skip(1);
    let charset = parameters
        .filter_map(|parameter| parameter.split_once('='))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("charset"))
        .and_then(|(_, value)| Encoding::for_label(value.trim().trim_matches('"').as_bytes()))
        .unwrap_or(UTF_8);
    let (text, _) = charset.decode_without_bom_handling(body);
    if text.contains('\0') {
        let kind = content_type.unwrap_or("unknown type");
        return format!("<binary body: {} bytes, {kind}>", body.len());
    }
    text.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cookies_that_are_kept() {
        let mut headers = HeaderMap::new();
        for cookie in [
            "a=1; Path=/; HttpOnly",
            "b=x=y",
            "gone=1; Max-Age=0",
            "old=1; Expires=Wed, 21 Oct 2015 07:28:00 GMT",
            "other=1; Domain=evil.test",
            "own=1; Domain=.a.test",
            "a=2",
        ] {
            headers.append(SET_COOKIE, HeaderValue::from_static(cookie));
        }
        let kept = json!({"a": "2", "b": "x=y", "own": "1"});
        assert_eq!(Value::from(cookies(&headers, "api.a.test")), kept);
    }

    #[test]
    fn bodies_are_decoded() {
        let latin = Some("text/plain; charset=\"ISO-8859-1\"");
        assert_eq!(decode(b"caf\xe9", latin), "café");
        assert_eq!(
            decode(b"caf\xe9", Some("text/plain; charset=nope")),
            "caf\u{fffd}"
        );
        assert_eq!(
            decode(b"\x00\x01", Some("image/png")),
            "<binary body: 2 bytes, image/png>"
        );
        assert_eq!(
            decode(b"\x00", None),
            "<binary body: 1 bytes, unknown type>"
        );
    }
}
