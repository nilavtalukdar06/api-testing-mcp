use std::sync::LazyLock;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use serde_json::{Map, Value, json};

use super::builder::{
    NewCase, PATH_PARAMETER, build_baseline, make_case, placeholder, status_assertion,
    variable_name,
};
use super::context::EndpointContext;
use super::sampling::properties;
use crate::compat::{dumps, text};
use crate::models::{Level, Operator, TestType};
use crate::schemas::{AssertionSpec, TestCaseSpec};
use crate::services::execution::auth::basic_header;

fn jwt(header: Value, payload: Value, signature: &str) -> String {
    let encode = |part: &Value| BASE64_URL_SAFE_NO_PAD.encode(dumps(part));
    format!("{}.{}.{signature}", encode(&header), encode(&payload))
}

static EXPIRED_JWT: LazyLock<String> = LazyLock::new(|| {
    jwt(
        json!({"alg": "HS256", "typ": "JWT"}),
        json!({"sub": "1", "exp": 1}),
        "aW52YWxpZA",
    )
});
static UNSIGNED_JWT: LazyLock<String> = LazyLock::new(|| {
    jwt(
        json!({"alg": "none", "typ": "JWT"}),
        json!({"sub": "1", "role": "admin"}),
        "",
    )
});

#[derive(Default)]
struct Attempt {
    title: String,
    headers: Map<String, Value>,
    query: Map<String, Value>,
}

impl Attempt {
    fn header(title: &str, name: &str, value: &str) -> Self {
        let headers = [(name.to_string(), value.into())].into_iter().collect();
        Attempt {
            title: title.into(),
            headers,
            ..Attempt::default()
        }
    }
}

fn credential_cases(context: &EndpointContext) -> Vec<TestCaseSpec> {
    let is = |scheme: &Value, key: &str, wanted: &str| {
        scheme
            .get(key)
            .is_some_and(|value| text(value).eq_ignore_ascii_case(wanted))
    };
    let mut attempts = vec![Attempt {
        title: "without credentials".into(),
        ..Attempt::default()
    }];

    let mut any_api_key = false;
    for scheme in context
        .schemes
        .iter()
        .filter(|scheme| scheme["type"] == "apiKey")
    {
        any_api_key = true;
        let name = text(&scheme["name"]);
        let title = format!("with an invalid {name}");
        attempts.push(match scheme["in"].as_str() {
            Some("query") => Attempt {
                title,
                query: [(name, "invalid-api-key".into())].into_iter().collect(),
                ..Attempt::default()
            },
            Some("cookie") => Attempt::header(&title, "Cookie", &format!("{name}=invalid-api-key")),
            _ => Attempt::header(&title, &name, "invalid-api-key"),
        });
    }

    let mut schemes = context.schemes.iter();
    let basic = schemes.any(|s| s["type"] == "basic" || is(s, "scheme", "basic"));
    if basic {
        let wrong = basic_header("invalid", "invalid");
        attempts.push(Attempt::header(
            "with wrong basic credentials",
            "Authorization",
            &wrong,
        ));
    }

    let mut schemes = context.schemes.iter();
    let bearer = schemes.any(|s| {
        s["type"] == "oauth2" || s["type"] == "openIdConnect" || is(s, "scheme", "bearer")
    });
    if bearer || !(any_api_key || basic) {
        for (title, value) in [
            ("with an invalid token", "Bearer invalid-token".to_string()),
            ("with an expired token", format!("Bearer {}", *EXPIRED_JWT)),
            (
                "with an unsigned (alg=none) token",
                format!("Bearer {}", *UNSIGNED_JWT),
            ),
            (
                "with a malformed Authorization header",
                "NotAScheme".to_string(),
            ),
        ] {
            attempts.push(Attempt::header(title, "Authorization", &value));
        }
    }

    let baseline = build_baseline(context);
    let cases = attempts.into_iter().map(|attempt| {
        let mut changed = baseline.clone();
        changed.headers.extend(attempt.headers);
        changed.query.extend(attempt.query);
        make_case(
            context,
            NewCase {
                title: &format!("rejected {}", attempt.title),
                description: None,
                test_type: TestType::Security,
                priority: Level::Critical,
                request: changed.request(false),
                assertions: vec![status_assertion([401, 403])],
            },
        )
    });
    cases.collect()
}

fn authorization_cases(context: &EndpointContext) -> Vec<TestCaseSpec> {
    let mut cases = Vec::new();
    if let Some(found) = PATH_PARAMETER.captures_iter(&context.operation.path).last() {
        let target = &found[1];
        let mut baseline = build_baseline(context);
        let other = placeholder(&format!("other_user_{}", variable_name(target)));
        baseline.path.insert(target.to_string(), other.into());
        cases.push(make_case(
            context,
            NewCase {
                title: &format!("cannot access another user's {target}"),
                description: Some("Set the variable to a resource owned by a different account."),
                test_type: TestType::Security,
                priority: Level::Critical,
                request: baseline.request(true),
                assertions: vec![status_assertion([403, 404])],
            },
        ));
    }

    if !["POST", "PUT", "PATCH"].contains(&context.operation.method.as_str()) {
        return cases;
    }
    let mut escalation = build_baseline(context);
    let declared = escalation
        .body_schema
        .as_ref()
        .map(properties)
        .unwrap_or_default();
    let mut extra = vec![("role", json!("admin")), ("is_admin", json!(true))];
    extra.retain(|(name, _)| !declared.contains_key(*name));
    if let Some(body) = escalation
        .body
        .as_object_mut()
        .filter(|_| !extra.is_empty())
    {
        let mut assertions = vec![status_assertion([200, 201, 202, 204, 400, 403, 422])];
        for (name, value) in extra {
            let field = format!("body.{name}");
            assertions.push(AssertionSpec::new(
                field,
                Operator::NotEquals,
                value.clone(),
            ));
            body.insert(name.to_string(), value);
        }
        cases.push(make_case(
            context,
            NewCase {
                title: "ignores privilege fields in the body",
                description: None,
                test_type: TestType::Security,
                priority: Level::High,
                request: escalation.request(true),
                assertions,
            },
        ));
    }
    cases
}

pub fn security_cases(context: &EndpointContext) -> Vec<TestCaseSpec> {
    if !context.secured {
        return Vec::new();
    }
    let mut cases = credential_cases(context);
    cases.extend(authorization_cases(context));
    cases
}
