use url::{ParseError, Url};

use crate::error::Result;
use crate::{bail, tool_error};

pub fn require_name(value: &str) -> Result<String> {
    let name = value.trim();
    if name.is_empty() {
        bail!("name must not be empty");
    }
    Ok(name.to_string())
}

pub fn require_http_url(value: &str, field: &str) -> Result<String> {
    let url = value.trim();
    let lowered = url.to_ascii_lowercase();
    if !lowered.starts_with("http://") && !lowered.starts_with("https://") {
        bail!("{field} must be an absolute http(s) URL");
    }
    let parsed = Url::parse(url).map_err(|error| match error {
        ParseError::EmptyHost => tool_error!("{field} must be an absolute http(s) URL"),
        error => tool_error!("{field} is not a valid URL: {error}"),
    })?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        bail!("{field} must not contain credentials; store them as environment variables instead");
    }
    Ok(url.to_string())
}

pub fn require_base_url(value: &str) -> Result<String> {
    let url = require_http_url(value, "base_url")?;
    if url.contains(['?', '#']) {
        bail!("base_url must not contain a query string or fragment");
    }
    Ok(url.trim_end_matches('/').to_string())
}

pub fn split_url(url: &str) -> (&str, &str) {
    let start = url.find("://").map_or(0, |index| index + 3);
    let rest = &url[start..];
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let path = if start == 0 {
        0
    } else {
        rest[..end].find('/').unwrap_or(end)
    };
    (&url[..start + path], &rest[path..end])
}

pub fn origin(url: &Url) -> (&str, Option<&str>, Option<u16>) {
    (url.scheme(), url.host_str(), url.port_or_known_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_are_split_as_written() {
        assert_eq!(
            split_url("http://a.test/x/{id}?q=/"),
            ("http://a.test", "/x/{id}")
        );
        assert_eq!(split_url("http://a.test?q"), ("http://a.test", ""));
        assert_eq!(split_url("/v1/x#y"), ("", "/v1/x"));
    }

    #[test]
    fn only_plain_http_urls_are_accepted() {
        assert_eq!(
            require_base_url(" https://a.test/v1/ ").unwrap(),
            "https://a.test/v1"
        );
        for url in [
            "ftp://a.test",
            "http://",
            "https://u:p@a.test",
            "a.test",
            "http://a:x/",
        ] {
            assert!(require_base_url(url).is_err(), "{url}");
        }
        assert!(require_base_url("http://a.test/?x=1").is_err());
    }
}
