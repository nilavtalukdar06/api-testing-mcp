use std::cmp::Reverse;
use std::net::{Ipv4Addr, Ipv6Addr};

use chrono::{NaiveDate, NaiveTime};
use jsonschema::error::{TypeKind, ValidationError, ValidationErrorKind as Kind};
use jsonschema::paths::{Location, LocationSegment};
use jsonschema::{Draft, Validator};
use serde_json::Value;

use super::responses::StoredResponse;
use crate::bail;
use crate::compat::{get, head, quoted, repr};
use crate::error::Result;
use crate::schemas::Violation;
use crate::services::execution::extraction::Segment;

const MAX_ERRORS: usize = 20;
const MAX_SCHEMA_ERROR: usize = 300;

pub fn body_location(path: &[Segment]) -> String {
    let mut location = "body".to_string();
    for segment in path {
        match segment {
            Segment::Index(index) => location.push_str(&format!("[{index}]")),
            Segment::Name(name) => {
                let plain = !name.starts_with(|c: char| c.is_ascii_digit() || c == '-')
                    && !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
                location.push_str(&if plain {
                    format!(".{name}")
                } else {
                    format!("[\"{name}\"]")
                });
            }
        }
    }
    location
}

pub struct Checker<'a> {
    schema: &'a Value,
    validator: Validator,
}

impl<'a> Checker<'a> {
    pub fn new(schema: &'a Value, default: Draft) -> Result<Self> {
        match options(schema, default).build(schema) {
            Ok(validator) => Ok(Checker { schema, validator }),
            Err(error) => {
                let message = describe(schema, &error);
                bail!(
                    "The schema cannot be applied: {}",
                    head(&message, MAX_SCHEMA_ERROR)
                )
            }
        }
    }

    pub fn for_user(schema: &'a Value) -> Result<Self> {
        let meta = match draft_of(schema, Draft::Draft202012) {
            Draft::Draft4 => jsonschema::draft4::meta::validator(),
            Draft::Draft6 => jsonschema::draft6::meta::validator(),
            Draft::Draft7 => jsonschema::draft7::meta::validator(),
            Draft::Draft201909 => jsonschema::draft201909::meta::validator(),
            _ => jsonschema::draft202012::meta::validator(),
        };
        if let Some(error) = meta.iter_errors(schema).next() {
            let message = describe(&Value::Null, &error);
            bail!("Invalid JSON Schema: {}", head(&message, MAX_SCHEMA_ERROR));
        }
        Checker::new(schema, Draft::Draft202012)
    }

    pub fn check(&self, body: &Value, response: &StoredResponse) -> (usize, Vec<Violation>) {
        let mut errors: Vec<_> = self.validator.iter_errors(body).collect();
        errors.sort_by_cached_key(|error| path_text(&typed_path(body, error.instance_path())));
        let shown = errors.iter().take(MAX_ERRORS).map(|error| {
            let error = closest(self.schema, error);
            Violation {
                location: body_location(&typed_path(body, error.instance_path())),
                message: response.show_text(&describe(self.schema, error)),
                rule: rule(self.schema, error),
            }
        });
        (errors.len(), shown.collect())
    }
}

fn draft_of(schema: &Value, default: Draft) -> Draft {
    match get(schema, "$schema")
        .and_then(Value::as_str)
        .map(|uri| uri.trim_end_matches('#'))
    {
        Some("http://json-schema.org/draft-04/schema") => Draft::Draft4,
        Some("http://json-schema.org/draft-06/schema") => Draft::Draft6,
        Some("http://json-schema.org/draft-07/schema") => Draft::Draft7,
        Some("https://json-schema.org/draft/2019-09/schema") => Draft::Draft201909,
        Some("https://json-schema.org/draft/2020-12/schema") => Draft::Draft202012,
        _ => default,
    }
}

fn options<'i>(schema: &Value, default: Draft) -> jsonschema::ValidationOptions<'i> {
    let draft = draft_of(schema, default);
    let mut options = jsonschema::options().offline().with_draft(draft);
    let known: Vec<_> = options
        .known_formats(draft)
        .into_iter()
        .map(str::to_string)
        .collect();
    for format in known.into_iter().filter(|format| format != "regex") {
        options = options.with_format(format, |_: &str| true);
    }
    options
        .with_format("email", |text: &str| text.contains('@'))
        .with_format("idn-email", |text: &str| text.contains('@'))
        .with_format("ipv4", |text: &str| text.parse::<Ipv4Addr>().is_ok())
        .with_format("ipv6", |text: &str| text.parse::<Ipv6Addr>().is_ok())
        .with_format("idn-hostname", |text: &str| {
            idna::domain_to_ascii_strict(text).is_ok()
        })
        .with_format("date", |text: &str| {
            text.len() == 10 && NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok()
        })
        .with_format("time", |text: &str| {
            NaiveTime::parse_from_str(text, "%H:%M:%S").is_ok()
        })
        .with_format("uuid", |text: &str| {
            text.len() == 36 && uuid::Uuid::try_parse(text).is_ok()
        })
        .should_validate_formats(true)
}

fn typed_path(body: &Value, location: &Location) -> Vec<Segment> {
    let mut node = Some(body);
    let mut path = Vec::new();
    for part in location.segments() {
        let is_array = node.is_some_and(Value::is_array);
        let segment = match part {
            LocationSegment::Index(index) if is_array => Segment::Index(index),
            other => Segment::Name(other.to_string()),
        };
        node = node.and_then(|node| match &segment {
            Segment::Index(index) => node.get(*index),
            Segment::Name(name) => node.get(name),
        });
        path.push(segment);
    }
    path
}

fn path_text(path: &[Segment]) -> String {
    let path: Vec<_> = path.iter().map(Segment::repr).collect();
    format!("{}]", path.join(", "))
}

fn keyword_value<'a>(schema: &'a Value, error: &ValidationError<'_>) -> Option<&'a Value> {
    schema.pointer(error.schema_path().as_str())
}

fn branches<'e>(error: &'e ValidationError<'_>) -> &'e [Vec<ValidationError<'static>>] {
    match error.kind() {
        Kind::AnyOf { context } | Kind::OneOfNotValid { context } => context,
        _ => &[],
    }
}

fn closest<'e>(schema: &Value, error: &'e ValidationError<'_>) -> &'e ValidationError<'e> {
    let branches = branches(error);
    if branches.is_empty() {
        return error;
    }
    let options = keyword_value(schema, error).and_then(Value::as_array);
    let last = options.and_then(|options| options.last());
    if last.is_some_and(|last| *last == serde_json::json!({"type": "null"}))
        && let Some(best) = best_match(schema, branches[0].iter())
    {
        return closest(schema, best);
    }
    descend(schema, error)
}

fn best_match<'e, 'i: 'e>(
    schema: &Value,
    errors: impl Iterator<Item = &'e ValidationError<'i>>,
) -> Option<&'e ValidationError<'e>> {
    let mut best: Option<&ValidationError<'_>> = None;
    for error in errors {
        if best.is_none_or(|best| relevance(schema, error) > relevance(schema, best)) {
            best = Some(error);
        }
    }
    best.map(|best| descend(schema, best))
}

fn descend<'e>(schema: &Value, error: &'e ValidationError<'_>) -> &'e ValidationError<'e> {
    let mut best: &ValidationError<'_> = error;
    loop {
        let mut nested: Vec<_> = branches(best).iter().flatten().collect();
        nested.sort_by_cached_key(|error| relevance(schema, error));
        match nested[..] {
            [] => return best,
            [first, second, ..] if relevance(schema, first) == relevance(schema, second) => {
                return best;
            }
            [first, ..] => best = first,
        }
    }
}

type Relevance = (Reverse<usize>, Vec<(usize, String)>, bool, bool);

fn relevance(schema: &Value, error: &ValidationError<'_>) -> Relevance {
    let path = error
        .instance_path()
        .segments()
        .map(|segment| match segment {
            LocationSegment::Index(index) => (index, String::new()),
            LocationSegment::Property(name) => (0, name.to_string()),
        });
    let path: Vec<_> = path.collect();
    let weak = matches!(error.kind().keyword(), "anyOf" | "oneOf");
    (
        Reverse(path.len()),
        path,
        !weak,
        !matches_type(schema, error),
    )
}

fn matches_type(schema: &Value, error: &ValidationError<'_>) -> bool {
    let path = error.schema_path().as_str();
    let parent = path
        .rsplit_once('/')
        .and_then(|(parent, _)| schema.pointer(parent));
    let instance = error.instance();
    let is = |kind: &Value| match kind.as_str() {
        Some("object") => instance.is_object(),
        Some("array") => instance.is_array(),
        Some("string") => instance.is_string(),
        Some("boolean") => instance.is_boolean(),
        Some("null") => instance.is_null(),
        Some("number") => instance.is_number(),
        Some("integer") => instance
            .as_f64()
            .is_some_and(|number| number.fract() == 0.0),
        _ => false,
    };
    match parent.and_then(|parent| get(parent, "type")) {
        Some(Value::Array(kinds)) => kinds.iter().any(is),
        Some(kind) => is(kind),
        None => false,
    }
}

fn dependency<'a>(
    schema: &'a Value,
    error: &'a ValidationError<'_>,
    property: &Value,
) -> Option<(&'a str, &'a str)> {
    let dependencies = keyword_value(schema, error)?.as_object()?;
    let (_, keyword) = error.schema_path().as_str().rsplit_once('/')?;
    let (cause, _) = dependencies.iter().find(|(name, needs)| {
        error.instance().get(name).is_some()
            && needs
                .as_array()
                .is_some_and(|needs| needs.contains(property))
    })?;
    Some((keyword, cause))
}

fn rule(schema: &Value, error: &ValidationError<'_>) -> String {
    let in_draft_4 = keyword_value(schema, error).is_some_and(Value::is_boolean);
    match error.kind() {
        Kind::FalseSchema => "None".to_string(),
        Kind::PropertyNames { error } => rule(schema, error),
        Kind::Required { property } => dependency(schema, error, property)
            .map_or("required", |(rule, _)| rule)
            .to_string(),
        Kind::ExclusiveMinimum { .. } if in_draft_4 => "minimum".to_string(),
        Kind::ExclusiveMaximum { .. } if in_draft_4 => "maximum".to_string(),
        kind => kind.keyword().to_string(),
    }
}

fn listed(names: &[String]) -> String {
    let quoted: Vec<_> = names.iter().map(|name| quoted(name)).collect();
    format!(
        "{} {}",
        quoted.join(", "),
        if names.len() == 1 { "was" } else { "were" }
    )
}

fn describe(schema: &Value, error: &ValidationError<'_>) -> String {
    let value = || repr(error.instance());
    let limited = |limit: u64, at_limit: u64, special: &str, usual: &str| {
        format!(
            "{} {}",
            value(),
            if limit == at_limit { special } else { usual }
        )
    };
    match error.kind() {
        Kind::AdditionalItems { limit } => {
            let extra = error
                .instance()
                .as_array()
                .into_iter()
                .flatten()
                .skip(*limit);
            let extra: Vec<_> = extra.map(repr).collect();
            let verb = if extra.len() == 1 { "was" } else { "were" };
            format!(
                "Additional items are not allowed ({} {verb} unexpected)",
                extra.join(", ")
            )
        }
        Kind::AdditionalProperties { unexpected } => {
            let mut unexpected = unexpected.clone();
            unexpected.sort();
            let path = error.schema_path().as_str();
            let parent = path
                .rsplit_once('/')
                .and_then(|(parent, _)| schema.pointer(parent));
            let patterns = parent.and_then(|parent| get(parent, "patternProperties"));
            match patterns.and_then(Value::as_object) {
                Some(patterns) if !patterns.is_empty() => {
                    let mut patterns: Vec<_> = patterns.keys().map(|p| quoted(p)).collect();
                    patterns.sort();
                    let names: Vec<_> = unexpected.iter().map(|name| quoted(name)).collect();
                    let verb = if names.len() == 1 { "does" } else { "do" };
                    format!(
                        "{} {verb} not match any of the regexes: {}",
                        names.join(", "),
                        patterns.join(", ")
                    )
                }
                _ => format!(
                    "Additional properties are not allowed ({} unexpected)",
                    listed(&unexpected)
                ),
            }
        }
        Kind::AnyOf { .. } | Kind::OneOfNotValid { .. } => {
            format!("{} is not valid under any of the given schemas", value())
        }
        Kind::OneOfMultipleValid { context } => {
            let options = keyword_value(schema, error).and_then(Value::as_array);
            let mut valid: Vec<_> = options
                .into_iter()
                .flatten()
                .zip(context)
                .filter(|(_, errors)| errors.is_empty())
                .map(|(option, _)| repr(option))
                .collect();
            valid.rotate_left(1);
            format!("{} is valid under each of {}", value(), valid.join(", "))
        }
        Kind::Constant { expected_value } => format!("{} was expected", repr(expected_value)),
        Kind::MaxContains { limit } => {
            format!("Too many items match the given schema (expected at most {limit})")
        }
        Kind::MinContains { limit } => {
            format!("Too few items match the given schema (expected at least {limit})")
        }
        Kind::Contains => format!(
            "{} does not contain items matching the given schema",
            value()
        ),
        Kind::Enum { options } => format!("{} is not one of {}", value(), repr(options)),
        Kind::ExclusiveMaximum { limit } => {
            format!(
                "{} is greater than or equal to the maximum of {}",
                value(),
                repr(limit)
            )
        }
        Kind::ExclusiveMinimum { limit } => {
            format!(
                "{} is less than or equal to the minimum of {}",
                value(),
                repr(limit)
            )
        }
        Kind::Maximum { limit } => {
            format!("{} is greater than the maximum of {}", value(), repr(limit))
        }
        Kind::Minimum { limit } => {
            format!("{} is less than the minimum of {}", value(), repr(limit))
        }
        Kind::FalseSchema => format!("False schema does not allow {}", value()),
        Kind::Format { format } => format!("{} is not a {}", value(), quoted(format)),
        Kind::MaxItems { limit } | Kind::MaxLength { limit } => {
            limited(*limit, 0, "is expected to be empty", "is too long")
        }
        Kind::MinItems { limit } | Kind::MinLength { limit } => {
            limited(*limit, 1, "should be non-empty", "is too short")
        }
        Kind::MaxProperties { limit } => limited(
            *limit,
            0,
            "is expected to be empty",
            "has too many properties",
        ),
        Kind::MinProperties { limit } => limited(
            *limit,
            1,
            "should be non-empty",
            "does not have enough properties",
        ),
        Kind::MultipleOf { multiple_of } => {
            let divisor = keyword_value(schema, error).cloned();
            let divisor = divisor.unwrap_or_else(|| (*multiple_of).into());
            format!("{} is not a multiple of {}", value(), repr(&divisor))
        }
        Kind::Not { schema } => {
            format!("{} should not be valid under {}", value(), repr(schema))
        }
        Kind::Pattern { pattern } => format!("{} does not match {}", value(), quoted(pattern)),
        Kind::PropertyNames { error } => describe(schema, error),
        Kind::Required { property } => match dependency(schema, error, property) {
            Some((_, cause)) => format!("{} is a dependency of {}", repr(property), quoted(cause)),
            None => format!("{} is a required property", repr(property)),
        },
        Kind::Type { kind } => {
            let kinds = match keyword_value(schema, error) {
                Some(Value::Array(kinds)) => kinds.iter().map(repr).collect(),
                Some(kind @ Value::String(_)) => vec![repr(kind)],
                _ => match kind {
                    TypeKind::Single(kind) => vec![quoted(&kind.to_string())],
                    TypeKind::Multiple(kinds) => kinds
                        .iter()
                        .map(|kind| quoted(&kind.to_string()))
                        .collect::<Vec<_>>(),
                },
            };
            format!("{} is not of type {}", value(), kinds.join(", "))
        }
        Kind::UnevaluatedProperties { unexpected } => {
            let mut unexpected = unexpected.clone();
            unexpected.sort();
            let listed = listed(&unexpected);
            format!("Unevaluated properties are not allowed ({listed} unexpected)")
        }
        Kind::UniqueItems => format!("{} has non-unique elements", value()),
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn errors_are_explained() {
        let body = json!({"a": 1, "s": "hello", "nested": {"k": "q"}, "list": [1, 1.0]});
        for (schema, rule_name, message) in [
            (
                json!({"required": ["zz"]}),
                "required",
                "'zz' is a required property",
            ),
            (
                json!({"properties": {"a": {"type": ["string", "null"]}}}),
                "type",
                "1 is not of type 'string', 'null'",
            ),
            (
                json!({"properties": {"s": {"minLength": 9}}}),
                "minLength",
                "'hello' is too short",
            ),
            (
                json!({"properties": {"list": {"uniqueItems": true}}}),
                "uniqueItems",
                "[1, 1.0] has non-unique elements",
            ),
            (
                json!({"dependentRequired": {"zz": ["b"], "a": ["yy"]}}),
                "dependentRequired",
                "'yy' is a dependency of 'a'",
            ),
            (
                json!({"properties": {"nested": {"anyOf": [
                    {"type": "object", "required": ["q"]}, {"type": "null"}
                ]}}}),
                "required",
                "'q' is a required property",
            ),
            (
                json!({"properties": {"nested": {"oneOf": [
                    {"type": "string"},
                    {"properties": {"k": {"type": "integer"}}}
                ]}}}),
                "type",
                "'q' is not of type 'integer'",
            ),
            (
                json!({
                    "$schema": "http://json-schema.org/draft-04/schema#",
                    "properties": {"a": {"minimum": 1, "exclusiveMinimum": true}}
                }),
                "minimum",
                "1 is less than or equal to the minimum of 1",
            ),
        ] {
            let checker = Checker::new(&schema, Draft::Draft202012).unwrap();
            let errors: Vec<_> = checker.validator.iter_errors(&body).collect();
            assert_eq!(errors.len(), 1, "{schema}");
            let error = closest(&schema, &errors[0]);
            assert_eq!(describe(&schema, error), message);
            assert_eq!(rule(&schema, error), rule_name);
        }
    }

    #[test]
    fn formats() {
        for (format, text, expected) in [
            ("date", "2024-02-30", false),
            ("date", "2024-02-29", true),
            ("date-time", "nonsense", true),
            ("time", "12:30:45", true),
            ("time", "12:30:45Z", false),
            ("email", "a@b", true),
            ("uuid", "6f1b2c3d000040008000000000000000", false),
            ("ipv6", "::1%eth0", false),
            ("regex", "(?=a)b", true),
            ("regex", "(", false),
            ("idn-hostname", "12:30", false),
        ] {
            let schema = json!({"format": format});
            let checker = Checker::new(&schema, Draft::Draft202012).unwrap();
            assert_eq!(
                checker.validator.is_valid(&json!(text)),
                expected,
                "{format} {text}"
            );
        }
    }

    #[test]
    fn inner_values_come_first() {
        let paths = [vec![], vec![Segment::Name("a".into())]];
        let nested = vec![Segment::Name("a".into()), Segment::Index(0)];
        assert!(path_text(&nested) < path_text(&paths[1]));
        assert!(path_text(&paths[1]) < path_text(&paths[0]));
    }
}
