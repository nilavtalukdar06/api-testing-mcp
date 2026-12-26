use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::Variables;
use crate::compat;
use crate::error::Result;
use crate::tool_error;

pub static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{\{\s*([A-Za-z_][A-Za-z0-9_.-]*)\s*(\|\s*json\s*)?\}\}").unwrap()
});

pub fn substitute(value: &Value, variables: &Variables) -> Result<Value> {
    Ok(match value {
        Value::String(text) => {
            if let Some(whole) = PLACEHOLDER.captures(text)
                && whole[0].len() == text.len()
                && whole.get(2).is_some()
            {
                let text = lookup(&whole[1], variables)?;
                return Ok(serde_json::from_str(text).unwrap_or_else(|_| text.into()));
            }
            substitute_text(text, variables)?.into()
        }
        Value::Object(map) => {
            let mut result = serde_json::Map::new();
            for (key, item) in map {
                let key = substitute(&key.as_str().into(), variables)?;
                result.insert(compat::text(&key), substitute(item, variables)?);
            }
            result.into()
        }
        Value::Array(items) => items
            .iter()
            .map(|item| substitute(item, variables))
            .collect::<Result<_>>()?,
        other => other.clone(),
    })
}

pub fn substitute_text(text: &str, variables: &Variables) -> Result<String> {
    let mut result = String::new();
    let mut end = 0;
    for found in PLACEHOLDER.captures_iter(text) {
        let whole = found.get(0).expect("group 0 always matches");
        result.push_str(&text[end..whole.start()]);
        result.push_str(lookup(&found[1], variables)?);
        end = whole.end();
    }
    result.push_str(&text[end..]);
    Ok(result)
}

fn lookup<'a>(name: &str, variables: &'a Variables) -> Result<&'a str> {
    let value = variables.get(name).map(String::as_str);
    value.ok_or_else(|| tool_error!("Unknown variable {{{{{name}}}}}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn placeholders_are_replaced_everywhere() {
        let variables = [("id", "7"), ("name", "a\"b"), ("x.y-z", "true")];
        let variables = variables
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .into();
        let given = json!({
            "a": ["{{id}}", "{{ id | json }}", "n={{id|json}}", 5, null],
            "{{id}}": {"b": "{{name}}-{{x.y-z}}", "c": "{{name|json}}", "d": "{{x.y-z|json}}"},
            "e": "{{ not a name }} {{1}}",
        });
        let expected = json!({
            "a": ["7", 7, "n=7", 5, null],
            "7": {"b": "a\"b-true", "c": "a\"b", "d": true},
            "e": "{{ not a name }} {{1}}",
        });
        assert_eq!(substitute(&given, &variables).unwrap(), expected);
        let error = substitute(&json!("{{nope}}"), &variables).unwrap_err();
        assert_eq!(error.to_string(), "Unknown variable {{nope}}");
    }
}
