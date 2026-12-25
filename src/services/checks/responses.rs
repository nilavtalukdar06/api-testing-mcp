use rusqlite::Connection;
use serde_json::Value;

use crate::compat::shorten;
use crate::db::{count, first};
use crate::error::Result;
use crate::models::{Environment, Id, RequestExecution};
use crate::services::execution::records::{current_secrets, get_execution, load_payload};
use crate::services::execution::redaction::Redactor;
use crate::services::execution::send::Outcome;
use crate::{bail, tool_error};

const MAX_SHOWN: usize = 500;

pub struct StoredResponse {
    pub execution: RequestExecution,
    pub status_code: i64,
    pub outcome: Outcome,
    redactor: Redactor,
}

impl StoredResponse {
    pub fn show(&self, value: &Value) -> Value {
        shorten(self.redactor.value(value), MAX_SHOWN)
    }

    pub fn show_text(&self, text: &str) -> String {
        crate::compat::text(&self.show(&text.into()))
    }

    pub fn json(&self) -> Result<Option<Value>> {
        if self.outcome.response.truncated {
            bail!("The stored response body was truncated");
        }
        Ok(serde_json::from_str(&self.outcome.response.body).ok())
    }
}

pub fn load_response(db: &Connection, execution_id: Id) -> Result<StoredResponse> {
    if count(
        db,
        "SELECT count(*) FROM test_executions WHERE id = ?",
        [execution_id],
    )? > 0
    {
        bail!(
            "That is a test run. These tools check single requests: use the execution_id returned \
             by execute_request"
        );
    }
    let execution = get_execution(db, execution_id)?;
    let status_code = execution.status_code.ok_or_else(|| {
        let error = execution
            .error_message
            .as_deref()
            .unwrap_or("unknown error");
        tool_error!("That request got no response: {error}")
    })?;

    let payload = load_payload(&execution)?;
    let mut secrets = payload.secrets;
    let environment: Option<Environment> = first(db, "WHERE id = ?", [execution.environment_id])?;
    if let Some(environment) = environment {
        secrets.extend(current_secrets(db, &environment)?);
    }
    Ok(StoredResponse {
        status_code,
        outcome: Outcome {
            status_code: Some(status_code),
            response: payload.response,
            duration_ms: execution.duration_ms,
            error: None,
        },
        redactor: Redactor::new(&secrets),
        execution,
    })
}
