use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use super::json_schema::body_location;
use super::responses::StoredResponse;
use crate::compat::equal;
use crate::schemas::{Change, ComparisonResult, Difference};
use crate::services::execution::extraction::Segment;
use crate::services::runs::assertions::parse_body;

const MAX_DIFFERENCES: usize = 50;
const VOLATILE_HEADERS: [&str; 15] = [
    "age",
    "cf-ray",
    "connection",
    "content-length",
    "date",
    "etag",
    "keep-alive",
    "server-timing",
    "set-cookie",
    "traceparent",
    "transfer-encoding",
    "x-correlation-id",
    "x-request-id",
    "x-response-time",
    "x-runtime",
];

struct Found<'a> {
    path: Vec<Segment>,
    change: Change,
    before: Option<&'a Value>,
    after: Option<&'a Value>,
}

fn walk<'a>(
    before: Option<&'a Value>,
    after: Option<&'a Value>,
    path: Vec<Segment>,
    found: &mut Vec<Found<'a>>,
) {
    let under = |segment: Segment| path.iter().cloned().chain([segment]).collect();
    let change = match (before, after) {
        (None, _) => Change::Added,
        (_, None) => Change::Removed,
        (Some(Value::Object(old)), Some(Value::Object(new))) => {
            let added = new.keys().filter(|key| !old.contains_key(*key));
            for key in old.keys().chain(added) {
                walk(
                    old.get(key),
                    new.get(key),
                    under(Segment::Name(key.clone())),
                    found,
                );
            }
            return;
        }
        (Some(Value::Array(old)), Some(Value::Array(new))) => {
            for index in 0..old.len().max(new.len()) {
                walk(
                    old.get(index),
                    new.get(index),
                    under(Segment::Index(index)),
                    found,
                );
            }
            return;
        }
        (Some(old), Some(new)) => {
            if std::mem::discriminant(old) != std::mem::discriminant(new) {
                Change::TypeChanged
            } else if !equal(old, new) {
                Change::Changed
            } else {
                return;
            }
        }
    };
    found.push(Found {
        path,
        change,
        before,
        after,
    });
}

fn is_ignored(location: &str, ignore: &[String]) -> bool {
    static INDEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\d+\]").unwrap());
    let general = INDEX.replace_all(location, "[*]");
    [location, &general].iter().any(|candidate| {
        ignore.iter().any(|prefix| {
            let rest = candidate.strip_prefix(prefix.as_str());
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[']))
        })
    })
}

pub fn compare(
    first: &StoredResponse,
    second: &StoredResponse,
    ignore: &[String],
) -> ComparisonResult {
    let show = |value: Option<&Value>| second.show(&first.show(value.unwrap_or(&Value::Null)));
    let difference = |(location, found): (String, Found<'_>)| Difference {
        path: location,
        change: found.change,
        before: show(found.before),
        after: show(found.after),
    };

    let headers_of = |response: &StoredResponse| -> Value {
        let headers = response.outcome.response.headers.iter();
        let steady = headers.filter(|(name, _)| !VOLATILE_HEADERS.contains(&name.as_str()));
        steady
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect::<Map<_, _>>()
            .into()
    };
    let lowered: Vec<_> = ignore.iter().map(|path| path.to_lowercase()).collect();
    let headers = (headers_of(first), headers_of(second));
    let mut header_differences = Vec::new();
    walk(
        Some(&headers.0),
        Some(&headers.1),
        Vec::new(),
        &mut header_differences,
    );
    let header_differences: Vec<_> = header_differences
        .into_iter()
        .map(|found| {
            let Some(Segment::Name(name)) = found.path.first() else {
                unreachable!()
            };
            (format!("headers.{name}"), found)
        })
        .filter(|(location, _)| !is_ignored(location, &lowered))
        .map(difference)
        .collect();

    let bodies = (
        parse_body(&first.outcome.response.body),
        parse_body(&second.outcome.response.body),
    );
    let mut body_differences = Vec::new();
    walk(
        Some(&bodies.0),
        Some(&bodies.1),
        Vec::new(),
        &mut body_differences,
    );
    let body_differences: Vec<_> = body_differences
        .into_iter()
        .map(|found| (body_location(&found.path), found))
        .filter(|(location, _)| !is_ignored(location, ignore))
        .collect();

    let status_same =
        first.status_code == second.status_code || ignore.iter().any(|path| path == "status");
    ComparisonResult {
        identical: status_same && header_differences.is_empty() && body_differences.is_empty(),
        status_codes: vec![first.status_code, second.status_code],
        duration_ms: vec![first.outcome.duration_ms, second.outcome.duration_ms],
        header_differences,
        body_difference_count: body_differences.len(),
        body_differences: body_differences
            .into_iter()
            .take(MAX_DIFFERENCES)
            .map(difference)
            .collect(),
        truncated_bodies: first.outcome.response.truncated || second.outcome.response.truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignored_paths_cover_what_is_under_them() {
        let ignore = ["body.items[*].id", "body.meta"].map(String::from);
        for (location, expected) in [
            ("body.items[3].id", true),
            ("body.items[3].name", false),
            ("body.meta.x", true),
            ("body.metadata", false),
            ("body", false),
        ] {
            assert_eq!(is_ignored(location, &ignore), expected, "{location}");
        }
    }
}
