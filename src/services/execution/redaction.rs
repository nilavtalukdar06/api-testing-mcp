use serde_json::{Map, Value};

use super::Secrets;
use crate::compat::{json_escape, length, quote, quote_plus};

pub const MASK: &str = "***";
const MIN_SECRET_LENGTH: usize = 6;
const SENSITIVE_HEADERS: [&str; 4] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "x-api-key",
];

pub struct Redactor {
    forms: Vec<String>,
}

impl Redactor {
    pub fn new(secrets: &Secrets) -> Self {
        let mut forms: Vec<_> = secrets
            .iter()
            .filter(|secret| length(secret) >= MIN_SECRET_LENGTH)
            .flat_map(|secret| {
                [
                    secret.clone(),
                    quote(secret, ""),
                    quote_plus(secret, ""),
                    json_escape(secret),
                ]
            })
            .collect();
        forms.sort_by_key(|form| (std::cmp::Reverse(length(form)), form.clone()));
        forms.dedup();
        Redactor { forms }
    }

    pub fn text(&self, text: &str) -> String {
        let mut text = text.to_string();
        for form in self.forms.iter() {
            if text.contains(form) {
                text = text.replace(form, MASK);
            }
        }
        text
    }

    pub fn optional(&self, text: Option<&str>) -> Option<String> {
        text.map(|text| self.text(text))
    }

    pub fn value(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => self.text(text).into(),
            Value::Array(items) => items.iter().map(|item| self.value(item)).collect(),
            Value::Object(map) => map
                .iter()
                .map(|(key, item)| (key.clone(), self.value(item)))
                .collect(),
            other => other.clone(),
        }
    }
}

pub fn mask_headers<'a, V: Into<Value>>(
    headers: impl IntoIterator<Item = (&'a String, V)>,
    extra: &[String],
) -> Value {
    let masked: Map<_, _> = headers
        .into_iter()
        .map(|(name, value)| {
            let sensitive = SENSITIVE_HEADERS
                .iter()
                .any(|known| name.eq_ignore_ascii_case(known))
                || extra.iter().any(|other| name.eq_ignore_ascii_case(other));
            (
                name.clone(),
                if sensitive { MASK.into() } else { value.into() },
            )
        })
        .collect();
    masked.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn secrets_are_masked_in_every_form() {
        let secrets = ["p@ss word/1", "short", "p@ss word/1 long", "quo\"te\né"];
        let redactor = Redactor::new(&secrets.map(String::from).into());
        let given = json!({
            "p@ss word/1": ["x p@ss word/1 long y", "p%40ss%20word%2F1", "p%40ss+word%2F1"],
            "b": "short quo\\\"te\\n\\u00e9",
            "c": 5,
        });
        let expected = json!({
            "p@ss word/1": ["x *** y", "***", "***"], "b": "short ***", "c": 5,
        });
        assert_eq!(redactor.value(&given), expected);
    }
}
