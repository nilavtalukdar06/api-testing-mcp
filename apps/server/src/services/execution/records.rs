use rusqlite::{Connection, params};
use serde_json::{Value, json};

use super::Secrets;
use super::auth::{find_profile, load_credentials};
use super::prepare::{PreparedRequest, environment_variables};
use super::redaction::{Redactor, mask_headers};
use super::send::{Outcome, Response};
use crate::compat::{dumps, head, length};
use crate::db::first;
use crate::error::Result;
use crate::models::{Environment, Id, RequestExecution};
use crate::schemas::{ExecutionDetails, ExecutionResult};
use crate::security::{decrypt_value, encrypt_value};
use crate::tool_error;

#[derive(serde::Deserialize)]
pub struct Payload {
    request: Value,
    pub response: Response,
    pub secrets: Secrets,
}

pub fn record_execution(
    db: &Connection,
    prepared: &PreparedRequest,
    outcome: &Outcome,
) -> Result<RequestExecution> {
    let redactor = Redactor::new(&prepared.secrets);
    let request = json!({
        "headers": mask_headers(prepared.header_pairs(), &prepared.sensitive_headers),
        "body": prepared.body,
    });
    let payload = json!({
        "request": redactor.value(&request),
        "response": outcome.response,
        "secrets": prepared.secrets,
    });
    let id = Id::new();
    db.execute(
        "INSERT INTO request_executions
         (id, api_id, environment_id, method, url, status_code, duration_ms, error_message,
          payload_encrypted)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            id,
            prepared.api_id,
            prepared.environment_id,
            prepared.method,
            redactor.text(&prepared.url),
            outcome.status_code,
            outcome.duration_ms,
            redactor.optional(outcome.error.as_deref()),
            encrypt_value(&dumps(&payload))?,
        ],
    )?;
    get_execution(db, id)
}

pub fn get_execution(db: &Connection, execution_id: Id) -> Result<RequestExecution> {
    first(db, "WHERE id = ?", [execution_id])?
        .ok_or_else(|| tool_error!("No execution with id {execution_id}"))
}

pub fn load_payload(execution: &RequestExecution) -> Result<Payload> {
    Ok(serde_json::from_str(&decrypt_value(
        &execution.payload_encrypted,
    )?)?)
}

pub fn current_secrets(db: &Connection, environment: &Environment) -> Result<Secrets> {
    let (_, mut secrets) = environment_variables(db, environment)?;
    if let Some(profile) = find_profile(db, environment.id)? {
        secrets.extend(load_credentials(&profile)?.secrets());
    }
    Ok(secrets)
}

pub fn describe_execution(
    db: &Connection,
    execution: RequestExecution,
    body_limit: Option<usize>,
) -> Result<ExecutionDetails> {
    let Payload {
        request,
        response,
        mut secrets,
    } = load_payload(&execution)?;
    let environment: Option<Environment> = first(db, "WHERE id = ?", [execution.environment_id])?;
    if let Some(environment) = &environment {
        secrets.extend(current_secrets(db, environment)?);
    }
    let redactor = Redactor::new(&secrets);
    let request = redactor.value(&request);

    let body = redactor.text(&response.body);
    let mut truncated = response.truncated;
    let body = match body_limit {
        Some(limit) if length(&body) > limit => {
            truncated = true;
            head(&body, limit).into()
        }
        _ => serde_json::from_str(&body).unwrap_or(Value::String(body)),
    };

    Ok(ExecutionDetails {
        result: ExecutionResult {
            execution_id: execution.id,
            environment: environment.map(|environment| environment.name),
            url: redactor.text(&execution.url),
            method: execution.method,
            status_code: execution.status_code,
            duration_ms: execution.duration_ms,
            error: redactor.optional(execution.error_message.as_deref()),
            response_headers: redactor.value(&response.headers.into()),
            response_body: body,
            body_truncated: truncated,
        },
        api_id: execution.api_id,
        environment_id: execution.environment_id,
        request_headers: request["headers"].clone(),
        request_body: request["body"].clone(),
        response_cookies: redactor.value(&response.cookies.into()),
        created_at: execution.created_at,
    })
}
