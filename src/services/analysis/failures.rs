use std::cmp::Reverse;

use indexmap::IndexMap;
use rusqlite::Connection;
use serde_json::Value;

use crate::compat::{head, quoted, repr};
use crate::db::{first, select};
use crate::error::Result;
use crate::models::{Endpoint, Id, Level, Operator, TestCase, TestExecution, TestType};
use crate::schemas::{
    AssertionDetail, FailedCaseRef, FailureAnalysis, FailureCategory, FailureDetails, HistoryEntry,
    StepDetail,
};
use crate::services::runs::results::{StepRun, case_runs, get_execution};
use crate::tool_error;

const HISTORY_LENGTH: usize = 10;
const MAX_CASES_PER_CATEGORY: usize = 20;

pub struct Cause {
    category: &'static str,
    severity: Level,
    likely_api_defect: bool,
    explanation: &'static str,
    next_step: &'static str,
}

static SECURITY_GAP: Cause = Cause {
    category: "security_gap",
    severity: Level::Critical,
    likely_api_defect: true,
    explanation: "A request that should have been refused or sanitised was accepted.",
    next_step: "Check the authentication and ownership checks in this endpoint's handler.",
};
static SERVER_ERROR: Cause = Cause {
    category: "server_error",
    severity: Level::High,
    likely_api_defect: true,
    explanation: "The API returned a 5xx, usually an unhandled exception.",
    next_step: "Look for this request in the server logs and handle the input or error.",
};
static VALIDATION_GAP: Cause = Cause {
    category: "validation_gap",
    severity: Level::Medium,
    likely_api_defect: true,
    explanation: "Invalid input was accepted.",
    next_step: "Add validation for the field named in the test case, or correct the spec if the \
        value is meant to be allowed.",
};
static RESPONSE_MISMATCH: Cause = Cause {
    category: "response_mismatch",
    severity: Level::Medium,
    likely_api_defect: true,
    explanation: "The status was as expected but the response content was not.",
    next_step: "Compare the handler's response with the spec and the failed assertions.",
};
static UNEXPECTED_STATUS: Cause = Cause {
    category: "unexpected_status",
    severity: Level::Medium,
    likely_api_defect: true,
    explanation: "The API answered with a status the test did not expect.",
    next_step: "Decide whether the handler or the test's expected status is wrong.",
};
static REJECTED_REQUEST: Cause = Cause {
    category: "rejected_request",
    severity: Level::Medium,
    likely_api_defect: false,
    explanation: "A request meant to be valid was refused as invalid. The generated values may \
        break a rule the spec does not declare.",
    next_step: "Read the response body; fix the test data, or the spec if it is missing the rule.",
};
static NOT_FOUND: Cause = Cause {
    category: "not_found",
    severity: Level::Medium,
    likely_api_defect: false,
    explanation: "The resource or route was not found, often because a variable holds an ID that \
        does not exist or the base URL is wrong.",
    next_step: "Check the URL, the ID variables and the environment's base_url.",
};
static AUTHENTICATION: Cause = Cause {
    category: "authentication",
    severity: Level::High,
    likely_api_defect: false,
    explanation: "The API refused the credentials for a request that should succeed.",
    next_step: "Check configure_auth and that any token variable is current.",
};
static TIMEOUT: Cause = Cause {
    category: "timeout",
    severity: Level::High,
    likely_api_defect: true,
    explanation: "The API did not answer in time.",
    next_step: "Check for slow queries or blocking calls, or raise the step's timeout_ms.",
};
static EXTRACTION_FAILED: Cause = Cause {
    category: "extraction_failed",
    severity: Level::Medium,
    likely_api_defect: false,
    explanation: "A value needed by a later step was not where the test looked.",
    next_step: "Fix the step's extract expression to match the response.",
};
static MISSING_VARIABLE: Cause = Cause {
    category: "missing_variable",
    severity: Level::Low,
    likely_api_defect: false,
    explanation: "The test uses a variable that is not set, so nothing was sent.",
    next_step: "Set it with set_request_variables and run again.",
};
static UNREACHABLE: Cause = Cause {
    category: "unreachable",
    severity: Level::Low,
    likely_api_defect: false,
    explanation: "No connection could be made to the API.",
    next_step: "Start the API, or check the environment's base_url.",
};
static REQUEST_ERROR: Cause = Cause {
    category: "request_error",
    severity: Level::Low,
    likely_api_defect: false,
    explanation: "The request could not be completed.",
    next_step: "Read the error message and check the test case and configuration.",
};

fn classify(test_type: TestType, run: &StepRun) -> &'static Cause {
    let error = run.result.error_message.as_deref().unwrap_or_default();
    let Some(status) = run.result.actual_status_code else {
        return match () {
            () if error.contains("Unknown variable") => &MISSING_VARIABLE,
            () if error.contains("ConnectError") || error.contains("ConnectTimeout") => {
                &UNREACHABLE
            }
            () if error.contains("Timeout") => &TIMEOUT,
            () => &REQUEST_ERROR,
        };
    };

    let status_checks = run.checks.iter().filter(|check| {
        check.field == "status" && matches!(check.operator, Operator::Equals | Operator::In)
    });
    let expected: Vec<i64> = status_checks
        .flat_map(|check| match &check.expected {
            Value::Array(values) => values.as_slice(),
            value => std::slice::from_ref(value),
        })
        .filter_map(Value::as_i64)
        .collect();
    let any_failed = run.failed_checks().next().is_some();

    match status {
        500.. => &SERVER_ERROR,
        ..=399 if test_type == TestType::Security && any_failed => &SECURITY_GAP,
        _ if !expected.is_empty() && !expected.contains(&status) => match status {
            ..=399 if expected.iter().all(|code| *code >= 400) => &VALIDATION_GAP,
            401 | 403 => &AUTHENTICATION,
            404 => &NOT_FOUND,
            400 | 422 => &REJECTED_REQUEST,
            _ => &UNEXPECTED_STATUS,
        },
        _ if any_failed => &RESPONSE_MISMATCH,
        _ if error.contains("could not extract") => &EXTRACTION_FAILED,
        401 | 403 => &AUTHENTICATION,
        404 => &NOT_FOUND,
        _ => &UNEXPECTED_STATUS,
    }
}

pub fn evidence_text(run: &StepRun) -> String {
    let mut parts: Vec<_> = run
        .failed_checks()
        .map(|check| {
            let message = check.message.as_ref().filter(|message| !message.is_empty());
            format!(
                "{} {} {}, got {}{}",
                check.field,
                check.operator,
                repr(&check.expected),
                repr(&check.actual),
                message
                    .map(|message| format!(" ({message})"))
                    .unwrap_or_default()
            )
        })
        .collect();
    parts.extend(
        run.result
            .error_message
            .clone()
            .filter(|error| !error.is_empty()),
    );
    head(&parts.join("; "), 300).to_string()
}

fn endpoint_label(db: &Connection, run: &StepRun) -> Result<Option<String>> {
    let endpoint: Option<Endpoint> = first(db, "WHERE id = ?", [run.step.endpoint_id])?;
    Ok(endpoint.map(|endpoint| format!("{} {}", endpoint.method, endpoint.path)))
}

pub fn analyze(db: &Connection, execution_id: Id) -> Result<FailureAnalysis> {
    let execution = get_execution(db, execution_id)?;
    let mut grouped: IndexMap<&str, (&Cause, Vec<FailedCaseRef>)> = IndexMap::new();
    for run in case_runs(db, &execution)? {
        let Some(failure) = run.failure() else {
            continue;
        };
        let cause = classify(run.case.test_type, failure);
        let (_, cases) = grouped
            .entry(cause.category)
            .or_insert_with(|| (cause, Vec::new()));
        cases.push(FailedCaseRef {
            test_case_id: run.case.id,
            endpoint: endpoint_label(db, failure)?,
            status_code: failure.result.actual_status_code,
            evidence: evidence_text(failure),
            name: run.case.name,
        });
    }

    let mut categories: Vec<_> = grouped
        .into_values()
        .map(|(cause, mut cases)| {
            let count = cases.len();
            cases.truncate(MAX_CASES_PER_CATEGORY);
            FailureCategory {
                category: cause.category,
                severity: cause.severity,
                likely_api_defect: cause.likely_api_defect,
                count,
                explanation: cause.explanation,
                next_step: cause.next_step,
                cases,
            }
        })
        .collect();
    categories.sort_by_key(|c| (!c.likely_api_defect, Reverse(c.severity), Reverse(c.count)));

    let failed: usize = categories.iter().map(|category| category.count).sum();
    let likely = categories
        .iter()
        .filter(|category| category.likely_api_defect);
    let defects: usize = likely.map(|category| category.count).sum();
    let summary = if execution.status.is_active() {
        format!("Still running; {failed} failures so far.")
    } else if failed == 0 {
        "No failed test cases.".to_string()
    } else {
        format!(
            "{failed} failed: {defects} look like API defects, {} like test setup problems.",
            failed - defects
        )
    };
    Ok(FailureAnalysis {
        execution_id: execution.id,
        status: execution.status,
        total: execution.total_tests,
        passed: execution.passed_tests,
        failed: execution.failed_tests,
        not_run: execution.total_tests - execution.passed_tests - execution.failed_tests,
        summary,
        categories,
    })
}

pub fn step_detail(run: StepRun) -> StepDetail {
    let StepRun {
        result,
        step,
        checks,
    } = run;
    let assertions = checks.into_iter().map(|check| AssertionDetail {
        field: check.field,
        operator: check.operator,
        expected: check.expected,
        actual: check.actual,
        passed: check.passed,
        message: check.message,
    });
    StepDetail {
        name: step.name,
        status: result.status,
        status_code: result.actual_status_code,
        duration_ms: result.duration_ms,
        error: result.error_message,
        request: result.request_data,
        response: result.response_data,
        assertions: assertions.collect(),
    }
}

pub fn failure_details(db: &Connection, test_case_id: Id) -> Result<FailureDetails> {
    let case: TestCase = first(db, "WHERE id = ?", [test_case_id])?
        .ok_or_else(|| tool_error!("No test case with id {test_case_id}"))?;
    let executions: Vec<TestExecution> = select(
        db,
        "WHERE id IN (SELECT execution_id FROM step_results WHERE test_case_id = ?)
         ORDER BY started_at DESC",
        [test_case_id],
    )?;

    let mut history = Vec::new();
    let mut latest_failure = None;
    for execution in executions {
        let mut runs = case_runs(db, &execution)?.into_iter();
        let Some(run) = runs.find(|run| run.case.id == case.id) else {
            continue;
        };
        history.push(HistoryEntry {
            execution_id: execution.id,
            status: run.status,
            started_at: execution.started_at,
        });
        if latest_failure.is_none()
            && let Some(cause) = run
                .failure()
                .map(|failure| classify(case.test_type, failure))
        {
            latest_failure = Some((execution.id, cause, run.steps));
        }
        if history.len() >= HISTORY_LENGTH && latest_failure.is_some() {
            break;
        }
    }
    let (execution_id, cause, steps) = latest_failure
        .ok_or_else(|| tool_error!("Test case {} has no recorded failure", quoted(&case.name)))?;
    let latest_status = history[0].status;
    history.truncate(HISTORY_LENGTH);
    Ok(FailureDetails {
        test_case_id: case.id,
        name: case.name,
        test_type: case.test_type,
        priority: case.priority,
        description: case.description,
        latest_status,
        execution_id,
        category: cause.category,
        likely_api_defect: cause.likely_api_defect,
        explanation: cause.explanation,
        next_step: cause.next_step,
        steps: steps.into_iter().map(step_detail).collect(),
        history,
    })
}
