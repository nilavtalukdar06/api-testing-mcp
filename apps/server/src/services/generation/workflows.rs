use std::cmp::Reverse;
use std::collections::HashSet;
use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Map, Value};

use super::builder::{
    PATH_PARAMETER, body_assertions, build_baseline, is_credential, placeholder, success_status,
    variable_name,
};
use super::context::EndpointContext;
use super::sampling::{flatten, property, schema_type};
use crate::compat::{head, length, quoted, squeeze};
use crate::error::Result;
use crate::models::{Level, Phase, TestType};
use crate::schemas::{StepSpec, TestCaseSpec};
use crate::{bail, tool_error};

const VERBS: [(&[&str], &str); 4] = [
    (
        &["POST"],
        "create add register submit post send place upload signup login signin authenticate",
    ),
    (
        &["GET"],
        "get fetch read view retrieve list show check verify search find see",
    ),
    (&["PUT", "PATCH"], "update edit change modify rename set"),
    (&["DELETE"], "delete remove destroy cancel"),
];
const LOGIN_WORDS: [&str; 3] = ["login", "signin", "authenticate"];
const SIGNUP_WORDS: [&str; 2] = ["signup", "register"];
const STOP_WORDS: &str =
    "a an the to of for with and new my their his her its that this it in on by user's all";
const TOKEN_FIELDS: [&str; 5] = ["access_token", "accessToken", "token", "jwt", "id_token"];

static EXPLICIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\s+(/[^\s,;]*)").unwrap()
});

fn verb_methods(verb: &str) -> Option<&'static [&'static str]> {
    let mut groups = VERBS.iter();
    let group = groups.find(|(_, verbs)| verbs.split(' ').any(|known| known == verb));
    group.map(|(methods, _)| *methods)
}

struct Match<'a> {
    context: &'a EndpointContext,
    text: String,
    is_login: bool,
}

fn is_separator(description: &str, found: &regex::Match<'_>) -> bool {
    static NEXT_VERB: LazyLock<Regex> = LazyLock::new(|| {
        let verbs = VERBS.iter().flat_map(|(_, verbs)| verbs.split(' '));
        let verbs: Vec<_> = verbs.collect();
        Regex::new(&format!(
            r"(?i)^(?:{}|log|sign|GET|POST|PUT|PATCH|DELETE)\b",
            verbs.join("|")
        ))
        .unwrap()
    });
    let text = found.as_str();
    if text.starts_with('.') {
        return description[..found.start()].ends_with(|c: char| c.is_ascii_alphabetic());
    }
    if text.starts_with(',') || head(text, 3).eq_ignore_ascii_case("and") {
        return NEXT_VERB.is_match(&description[found.end()..]);
    }
    true
}

fn split_steps(description: &str) -> Vec<String> {
    static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\n|;|->|→|\bthen\b|\bafter that\b|\bfinally\b|\.\s|(?:,|\band\b)\s*")
            .unwrap()
    });
    static EDGES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*(?:\d+[.)]|[-*])\s*|\s+and\s*$").unwrap());

    let mut parts = Vec::new();
    let mut start = 0;
    let mut position = 0;
    while let Some(found) = SEPARATOR.find_at(description, position) {
        if is_separator(description, &found) {
            parts.push(&description[start..found.start()]);
            start = found.end();
            position = found.end();
        } else {
            position = found.start() + 1;
        }
    }
    parts.push(&description[start..]);

    let cleaned = parts.into_iter().map(|part| {
        EDGES
            .replace_all(part, "")
            .trim_matches([' ', '.', ','])
            .to_string()
    });
    let filler = ["", "and", "first", "next"];
    cleaned
        .filter(|part| !filler.contains(&part.to_lowercase().as_str()))
        .collect()
}

fn singular(word: &str) -> String {
    if let Some(stem) = word.strip_suffix("ies").filter(|_| word.len() > 4) {
        return format!("{stem}y");
    }
    if word.ends_with("sses") || word.ends_with("xes") {
        return word[..word.len() - 2].to_string();
    }
    match word.strip_suffix('s') {
        Some(stem) if !word.ends_with("ss") => stem.to_string(),
        _ => word.to_string(),
    }
}

fn words(text: &str) -> Vec<String> {
    static LOGIN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(log|sign)(?:s|ed|ged|ned)?[ -]?(in|up)\b").unwrap());
    static CAMEL: LazyLock<Regex> = LazyLock::new(|| Regex::new("([a-z0-9])([A-Z])").unwrap());
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new("[a-z0-9']+").unwrap());
    let text = LOGIN.replace_all(text, "${1}${2}");
    let text = CAMEL.replace_all(&text, "${1} ${2}").to_lowercase();
    WORD.find_iter(&text)
        .map(|word| singular(word.as_str()))
        .collect()
}

fn resources(path: &str) -> Vec<String> {
    path.split('/')
        .filter(|segment| !segment.starts_with('{'))
        .flat_map(words)
        .collect()
}

fn score(text: &str, context: &EndpointContext) -> usize {
    let spoken = words(text);
    let verb = spoken
        .iter()
        .find(|word| verb_methods(word).is_some())
        .map(String::as_str);
    let operation = &context.operation;
    let methods = verb.and_then(verb_methods);
    if methods.is_some_and(|methods| !methods.contains(&operation.method.as_str())) {
        return 0;
    }
    let is_noun =
        |word: &&String| verb_methods(word).is_none() && !STOP_WORDS.split(' ').any(|w| w == *word);
    let nouns: HashSet<_> = spoken.iter().filter(is_noun).cloned().collect();
    let path_words = resources(&operation.path);
    let in_path: HashSet<_> = path_words.iter().cloned().collect();
    let described: HashSet<_> = words(&format!(
        "{} {} {}",
        operation.summary.as_deref().unwrap_or_default(),
        operation.operation_id.as_deref().unwrap_or_default(),
        operation.tags.join(" ")
    ))
    .into_iter()
    .collect();

    let mut score =
        3 * nouns.intersection(&in_path).count() + nouns.intersection(&described).count();
    let verb = verb.unwrap_or_default();
    let is_login = LOGIN_WORDS.contains(&verb);
    if is_login || SIGNUP_WORDS.contains(&verb) {
        let aliases: &[&str] = if is_login {
            &["login", "signin", "auth", "token", "session"]
        } else {
            &["register", "signup"]
        };
        if aliases
            .iter()
            .any(|alias| in_path.contains(*alias) || described.contains(*alias))
        {
            score += 6;
        } else if !is_login && (in_path.contains("user") || in_path.contains("account")) {
            score += 2;
        }
    }
    if score == 0 {
        return 0;
    }
    if path_words.last().is_some_and(|last| nouns.contains(last)) {
        score += 2;
    }
    let is_item = operation.path.trim_end_matches('/').ends_with('}');
    let wants_many = ["list", "search"].contains(&verb)
        || text
            .to_lowercase()
            .split_whitespace()
            .any(|word| word == "all");
    let fits = match operation.method.as_str() {
        "GET" => is_item != wants_many,
        "POST" => !is_item,
        _ => false,
    };
    score + usize::from(fits)
}

#[derive(Default)]
struct Matched<'a> {
    matches: Vec<Match<'a>>,
    unmatched: Vec<String>,
    notes: Vec<String>,
}

fn match_steps<'a>(description: &str, contexts: &'a [EndpointContext]) -> Matched<'a> {
    let mut result = Matched::default();
    for text in split_steps(description) {
        let is_login = words(&text)
            .iter()
            .any(|word| LOGIN_WORDS.contains(&word.as_str()));
        if let Some(explicit) = EXPLICIT.captures(&text) {
            let label = format!("{} {}", &explicit[1], explicit[2].trim_end_matches('.'));
            let label = label.to_lowercase();
            match contexts
                .iter()
                .rev()
                .find(|c| c.label().to_lowercase() == label)
            {
                Some(context) => {
                    let is_login = is_login || context.operation.path.contains("login");
                    result.matches.push(Match {
                        context,
                        text,
                        is_login,
                    });
                }
                None => result.unmatched.push(text),
            }
            continue;
        }
        let mut ranked: Vec<_> = contexts.iter().map(|c| (score(&text, c), c)).collect();
        ranked.sort_by_key(|(score, c)| (Reverse(*score), length(&c.operation.path)));
        let Some((best_score, context)) = ranked.first().copied().filter(|(score, _)| *score > 0)
        else {
            result.unmatched.push(text);
            continue;
        };
        let tied = ranked[1..].iter().filter(|(score, _)| *score == best_score);
        let tied: Vec<_> = tied.take(3).map(|(_, c)| c.label()).collect();
        if !tied.is_empty() {
            result.notes.push(format!(
                "{} matched {}; also possible: {}",
                quoted(&text),
                context.label(),
                tied.join(", ")
            ));
        }
        result.matches.push(Match {
            context,
            text,
            is_login,
        });
    }
    result
}

fn find_field(schema: &Value, names: &[&str]) -> Option<String> {
    let schema = flatten(schema);
    if schema_type(&schema) == Some("array") {
        let inner = find_field(schema.get("items")?, names)?;
        return Some(inner.replacen("body", "body[0]", 1));
    }
    let properties = schema.get("properties").and_then(Value::as_object)?;
    if let Some(name) = names.iter().find(|name| properties.contains_key(**name)) {
        return Some(format!("body.{name}"));
    }
    ["data", "result", "items"].iter().find_map(|wrapper| {
        let inner = find_field(properties.get(*wrapper)?, names)?;
        Some(inner.replacen("body", &format!("body.{wrapper}"), 1))
    })
}

fn id_variables(context: &EndpointContext) -> IndexMap<String, (String, String)> {
    let mut found = IndexMap::new();
    let mut resource = "resource".to_string();
    for segment in context.operation.path.split('/') {
        let parameter = PATH_PARAMETER
            .captures(segment)
            .filter(|c| c[0].len() == segment.len());
        if let Some(parameter) = parameter {
            let name = &parameter[1];
            let variable = match name.eq_ignore_ascii_case("id") {
                true => format!("{resource}_id"),
                false => variable_name(name),
            };
            found.insert(name.to_string(), (resource.clone(), variable));
        } else if let Some(last) = resources(segment).pop() {
            resource = last;
        }
    }
    found
}

fn provide(
    steps: &mut [StepSpec],
    matches: &[Match<'_>],
    resource: &str,
    variable: &str,
    notes: &mut Vec<String>,
) -> bool {
    if steps.iter().any(|step| step.extract.contains_key(variable)) {
        return true;
    }
    let (snake, camel) = (format!("{resource}_id"), format!("{resource}Id"));
    let names = ["id", &snake, &camel, "uuid"];
    for (step, matched) in steps.iter_mut().zip(matches).rev() {
        let operation = &matched.context.operation;
        if resources(&operation.path)
            .last()
            .is_none_or(|last| last != resource)
            || !["POST", "GET", "PUT"].contains(&operation.method.as_str())
        {
            continue;
        }
        let expression = match find_field(matched.context.success_schema(), &names) {
            Some(expression) => expression,
            None if operation.method == "POST" => {
                let label = operation.label();
                notes.push(format!("Assumed {label} returns the new ID in body.id"));
                "body.id".to_string()
            }
            None => continue,
        };
        step.extract.insert(variable.to_string(), expression.into());
        return true;
    }
    false
}

fn referenced_resource(field: &str) -> Option<String> {
    let name = field
        .strip_suffix("_id")
        .or_else(|| field.strip_suffix("Id"))?;
    words(name).last().map(|word| singular(word))
}

pub fn build_workflow(
    description: &str,
    contexts: &[EndpointContext],
) -> Result<(TestCaseSpec, Vec<String>)> {
    let Matched {
        matches,
        unmatched,
        mut notes,
    } = match_steps(description, contexts);
    if !unmatched.is_empty() {
        let unmatched: Vec<_> = unmatched.iter().map(|text| quoted(text)).collect();
        let available: Vec<_> = contexts.iter().take(30).map(|c| c.label()).collect();
        bail!(
            "Could not match these steps to an endpoint: {}. Write them as 'METHOD /path'. \
             Endpoints include: {}",
            unmatched.join("; "),
            available.join(", ")
        );
    }
    let first = matches
        .first()
        .ok_or_else(|| tool_error!("The description contains no steps"))?;
    let api_id = first.context.api_id;

    let mut steps: Vec<StepSpec> = Vec::new();
    let mut token_available = false;
    for (number, matched) in matches.iter().enumerate() {
        let context = matched.context;
        let mut baseline = build_baseline(context);

        for (name, (resource, variable)) in id_variables(context) {
            provide(&mut steps, &matches, &resource, &variable, &mut notes);
            baseline.path.insert(name, placeholder(&variable).into());
        }

        let fields = baseline.body.as_object().into_iter().flat_map(Map::keys);
        for name in fields.cloned().collect::<Vec<_>>() {
            if is_credential(&name) {
                baseline.body[&name] = placeholder(&name.to_lowercase()).into();
                continue;
            }
            let Some(resource) = referenced_resource(&name) else {
                continue;
            };
            let variable = variable_name(&name);
            if provide(&mut steps, &matches, &resource, &variable, &mut notes) {
                let declared = baseline.body_schema.as_ref().map(|s| property(s, &name));
                let is_text = declared.as_ref().and_then(schema_type) == Some("string");
                baseline.body[&name] = match is_text {
                    true => placeholder(&name).into(),
                    false => format!("{{{{{variable}|json}}}}").into(),
                };
            }
        }

        let public = !context.secured && context.operation.security.is_some();
        if token_available && !public && !matched.is_login {
            baseline
                .headers
                .insert("Authorization".into(), "Bearer {{auth_token}}".into());
        }

        let mut assertions = vec![success_status(context)];
        assertions.extend(body_assertions(context));
        let mut extract = Map::new();
        if matched.is_login {
            match find_field(context.success_schema(), &TOKEN_FIELDS) {
                Some(expression) => {
                    extract.insert("auth_token".into(), expression.into());
                    token_available = true;
                }
                None => {
                    notes.push(format!(
                        "No token found in the response of {}",
                        context.label()
                    ));
                }
            }
        }
        steps.push(StepSpec {
            name: format!("{}. {}", number + 1, matched.text),
            endpoint_id: Some(context.endpoint_id),
            request: baseline.request(!matched.is_login),
            extract,
            assertions,
            timeout_ms: None,
        });
    }

    let case = TestCaseSpec {
        api_id,
        name: format!("Workflow: {}", head(&squeeze(description), 120)),
        description: Some(description.to_string()),
        test_type: TestType::HappyPath,
        priority: Level::High,
        phase: Phase::Test,
        steps,
    };
    Ok((case, notes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_are_split_into_steps() {
        for (description, expected) in [
            (
                "log in, then create an order and get the order",
                vec!["log in", "create an order", "get the order"],
            ),
            (
                "1. Sign up. 2. Log in; list orders",
                vec!["Sign up", "Log in", "list orders"],
            ),
            (
                "- POST /a, /b\n- delete salt and pepper",
                vec!["POST /a, /b", "delete salt and pepper"],
            ),
            (
                "Create a user -> finally remove it.",
                vec!["Create a user", "remove it"],
            ),
            ("", vec![]),
        ] {
            assert_eq!(split_steps(description), expected, "{description}");
        }
    }

    #[test]
    fn words_are_normalized() {
        let expected = ["login", "order", "category", "box", "address", "user", "id"];
        assert_eq!(
            words("Logged in orders Categories boxes addresses userId"),
            expected
        );
    }
}
