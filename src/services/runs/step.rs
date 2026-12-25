use std::time::Duration;

use rusqlite::params;
use serde_json::{Map, Value, json};

use super::assertions::{Verdict, evaluate, parse_body};
use super::plan::PlannedStep;
use super::runner::Target;
use crate::compat::{shorten, text};
use crate::db::{self, first};
use crate::error::{Error, Result};
use crate::models::{AsJson, Assertion, Id, StepStatus};
use crate::schemas::RequestSpec;
use crate::services::execution::extraction::{extract_value, is_sensitive_name};
use crate::services::execution::prepare::{PreparedRequest, RequestOptions, prepare_request};
use crate::services::execution::redaction::{MASK, Redactor, mask_headers};
use crate::services::execution::send::{Outcome, TIMEOUT, send_request};
use crate::services::execution::{Secrets, Variables};
use crate::tool_error;

const MAX_STORED_BODY: usize = 20_000;
const MAX_STORED_VALUE: usize = 1_000;
const SENSITIVE_FIELDS: [&str; 12] = [
    "access_token",
    "accesstoken",
    "refresh_token",
    "refreshtoken",
    "id_token",
    "token",
    "jwt",
    "password",
    "secret",
    "client_secret",
    "api_key",
    "apikey",
];

fn sensitive_values(node: &Value, found: &mut Secrets) {
    match node {
        Value::Object(map) => {
            for (key, value) in map {
                match value {
                    Value::String(text)
                        if SENSITIVE_FIELDS.contains(&key.to_lowercase().as_str()) =>
                    {
                        found.insert(text.clone());
                    }
                    other => sensitive_values(other, found),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| sensitive_values(item, found)),
        _ => {}
    }
}

fn prepare(target: &Target, step: &PlannedStep, variables: &Variables) -> Result<PreparedRequest> {
    let mut spec: RequestSpec = serde_json::from_value(step.request.clone())
        .map_err(|error| tool_error!("The saved request is not valid: {error}"))?;
    spec.api_id = Some(target.api_id);
    db::read(|db| {
        let environment = first(db, "WHERE id = ?", [target.environment_id])?;
        prepare_request(
            db,
            &spec,
            RequestOptions {
                environment,
                overrides: Some(variables),
            },
        )
    })
}

pub fn run_step(
    target: &Target,
    case_id: Id,
    step: &PlannedStep,
    variables: &mut Variables,
) -> Result<bool> {
    let mut prepared = match prepare(target, step, variables) {
        Ok(prepared) => prepared,
        Err(Error::Tool(message)) => {
            record(
                target,
                case_id,
                step,
                StepStatus::Failed,
                Some(message),
                None,
            )?;
            return Ok(false);
        }
        Err(error) => return Err(error),
    };
    let sensitive = variables.iter().filter(|(name, _)| is_sensitive_name(name));
    prepared
        .secrets
        .extend(sensitive.map(|(_, value)| value.clone()));

    let timeout = step.timeout_ms.filter(|timeout| *timeout > 0);
    let timeout = timeout.map_or(TIMEOUT, |timeout| Duration::from_millis(timeout as u64));
    let outcome = send_request(&mut prepared, timeout);

    let mut verdicts = Vec::new();
    let mut problems = Vec::new();
    if let Some(error) = &outcome.error {
        problems.push(error.clone());
    } else {
        verdicts.extend(step.assertions.iter().map(|assertion| {
            let Assertion {
                field,
                operator,
                expected_value,
                ..
            } = assertion;
            (
                assertion,
                evaluate(field, *operator, expected_value, &outcome),
            )
        }));
        if let (true, Some(status @ 400..)) = (step.assertions.is_empty(), outcome.status_code) {
            problems.push(format!(
                "HTTP {status} (a step without assertions expects a status below 400)"
            ));
        }
    }

    if problems.is_empty() && verdicts.iter().all(|(_, verdict)| verdict.passed) {
        for (name, expression) in &step.extract {
            let expression = text(expression);
            match extract_value(&expression, outcome.status_code, &outcome.response) {
                Ok(value) => {
                    if is_sensitive_name(&format!("{name} {expression}")) {
                        prepared.secrets.insert(value.clone());
                    }
                    variables.insert(name.clone(), value);
                }
                Err(error) => {
                    problems.push(format!("could not extract {name} ({expression}): {error}"));
                }
            }
        }
    }

    let passed = problems.is_empty() && verdicts.iter().all(|(_, verdict)| verdict.passed);
    let status = if passed {
        StepStatus::Passed
    } else {
        StepStatus::Failed
    };
    let error = (!problems.is_empty()).then(|| problems.join("; "));
    let exchange = Exchange {
        prepared,
        outcome,
        verdicts,
    };
    record(target, case_id, step, status, error, Some(exchange))?;
    Ok(passed)
}

pub fn record_skipped(target: &Target, case_id: Id, step: &PlannedStep) -> Result<()> {
    let error = "an earlier step failed".to_string();
    record(
        target,
        case_id,
        step,
        StepStatus::Skipped,
        Some(error),
        None,
    )
}

struct Exchange<'a> {
    prepared: PreparedRequest,
    outcome: Outcome,
    verdicts: Vec<(&'a Assertion, Verdict)>,
}

fn record(
    target: &Target,
    case_id: Id,
    step: &PlannedStep,
    status: StepStatus,
    error: Option<String>,
    exchange: Option<Exchange<'_>>,
) -> Result<()> {
    let mut secrets = Secrets::new();
    let mut body = Value::Null;
    if let Some(Exchange {
        prepared, outcome, ..
    }) = &exchange
    {
        body = parse_body(&outcome.response.body);
        secrets.extend(prepared.secrets.clone());
        sensitive_values(&body, &mut secrets);
        secrets.extend(outcome.response.cookies.values().map(text));
    }
    let redactor = Redactor::new(&secrets);

    let mut request_data = Value::Null;
    let mut response_data = Value::Null;
    if let Some(Exchange {
        prepared, outcome, ..
    }) = &exchange
    {
        request_data = redactor.value(&json!({
            "method": prepared.method,
            "url": prepared.url,
            "headers": mask_headers(prepared.header_pairs(), &prepared.sensitive_headers),
            "body": prepared.body,
        }));
        let headers = outcome
            .response
            .headers
            .iter()
            .map(|(name, value)| (name, value.clone()));
        let headers = mask_headers(headers, &["set-cookie".to_string()]);
        let cookies = outcome.response.cookies.keys();
        response_data = json!({
            "headers": redactor.value(&headers),
            "cookies": cookies.map(|name| (name.clone(), MASK.into())).collect::<Map<_, _>>(),
            "body": shorten(redactor.value(&body), MAX_STORED_BODY),
        });
    }
    let status_code = exchange
        .as_ref()
        .and_then(|exchange| exchange.outcome.status_code);
    let duration_ms = exchange
        .as_ref()
        .and_then(|exchange| exchange.outcome.duration_ms);

    db::write(|db| {
        let id = Id::new();
        db.execute(
            "INSERT INTO step_results
             (id, execution_id, test_case_id, test_step_id, status, request_data, response_data,
              actual_status_code, duration_ms, error_message)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                id,
                target.execution_id,
                case_id,
                step.id,
                status,
                AsJson(&request_data),
                AsJson(&response_data),
                status_code,
                duration_ms,
                redactor.optional(error.as_deref()),
            ],
        )?;
        for (assertion, verdict) in exchange.iter().flat_map(|exchange| &exchange.verdicts) {
            let status = if verdict.passed {
                StepStatus::Passed
            } else {
                StepStatus::Failed
            };
            let actual = shorten(redactor.value(&verdict.actual), MAX_STORED_VALUE);
            db.execute(
                "INSERT INTO assertion_results
                 (id, step_result_id, assertion_id, status, actual_value, expected_value,
                  error_message)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
                params![
                    Id::new(),
                    id,
                    assertion.id,
                    status,
                    AsJson(&actual),
                    AsJson(&assertion.expected_value),
                    redactor.optional(verdict.message.as_deref()),
                ],
            )?;
        }
        Ok(())
    })
}
