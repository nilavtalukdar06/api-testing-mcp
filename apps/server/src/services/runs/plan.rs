use rusqlite::Connection;
use serde_json::{Map, Value};

use crate::error::Result;
use crate::models::{Assertion, Id, TestCase};

pub struct PlannedStep {
    pub id: Id,
    pub request: Value,
    pub extract: Map<String, Value>,
    pub timeout_ms: Option<i64>,
    pub assertions: Vec<Assertion>,
}

pub struct PlannedCase {
    pub id: Id,
    pub steps: Vec<PlannedStep>,
}

pub struct RunPlan {
    pub setup: Vec<PlannedCase>,
    pub tests: Vec<PlannedCase>,
    pub cleanup: Vec<PlannedCase>,
}

pub fn plan_case(db: &Connection, case: &TestCase) -> Result<PlannedCase> {
    let steps = case.steps(db)?;
    let assertions = case.assertions(db)?;
    let last = steps.last().map(|step| step.id);
    let steps = steps.into_iter().map(|step| PlannedStep {
        assertions: assertions
            .iter()
            .filter(|assertion| assertion.test_step_id.or(last) == Some(step.id))
            .cloned()
            .collect(),
        id: step.id,
        request: step.request_config,
        extract: step
            .extract_variables
            .as_object()
            .cloned()
            .unwrap_or_default(),
        timeout_ms: step.timeout_ms,
    });
    Ok(PlannedCase {
        id: case.id,
        steps: steps.collect(),
    })
}
