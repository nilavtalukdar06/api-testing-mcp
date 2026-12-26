use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::models::{Id, Level, Operator, RegressionType, RunStatus, StepStatus, TestType, Time};
use crate::services::runs::results::CaseStatus;

#[derive(Serialize, JsonSchema)]
pub struct FailedCaseRef {
    pub test_case_id: Id,
    pub name: String,
    pub endpoint: Option<String>,
    pub status_code: Option<i64>,
    pub evidence: String,
}

#[derive(Serialize, JsonSchema)]
pub struct FailureCategory {
    pub category: &'static str,
    pub severity: Level,
    #[schemars(description = "False when the test setup is the more probable cause.")]
    pub likely_api_defect: bool,
    pub count: usize,
    pub explanation: &'static str,
    pub next_step: &'static str,
    pub cases: Vec<FailedCaseRef>,
}

#[derive(Serialize, JsonSchema)]
pub struct FailureAnalysis {
    pub execution_id: Id,
    pub status: RunStatus,
    pub total: i64,
    pub passed: i64,
    pub failed: i64,
    pub not_run: i64,
    pub summary: String,
    #[schemars(description = "Likely API defects first, most severe first.")]
    pub categories: Vec<FailureCategory>,
}

#[derive(Serialize, JsonSchema)]
pub struct AssertionDetail {
    pub field: String,
    pub operator: Operator,
    pub expected: Value,
    pub actual: Value,
    pub passed: bool,
    pub message: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct StepDetail {
    pub name: String,
    pub status: StepStatus,
    pub status_code: Option<i64>,
    pub duration_ms: Option<i64>,
    pub error: Option<String>,
    pub request: Value,
    pub response: Value,
    pub assertions: Vec<AssertionDetail>,
}

#[derive(Serialize, JsonSchema)]
pub struct HistoryEntry {
    pub execution_id: Id,
    pub status: CaseStatus,
    pub started_at: Option<Time>,
}

#[derive(Serialize, JsonSchema)]
pub struct FailureDetails {
    pub test_case_id: Id,
    pub name: String,
    pub test_type: TestType,
    pub priority: Level,
    pub description: Option<String>,
    pub latest_status: CaseStatus,
    #[schemars(description = "The most recent execution in which the case failed.")]
    pub execution_id: Id,
    pub category: &'static str,
    pub likely_api_defect: bool,
    pub explanation: &'static str,
    pub next_step: &'static str,
    pub steps: Vec<StepDetail>,
    #[schemars(description = "Newest first. A mix of passes and failures suggests a flaky test.")]
    pub history: Vec<HistoryEntry>,
}

#[derive(Serialize, JsonSchema)]
pub struct BaselineSummary {
    pub baseline_id: Id,
    pub name: String,
    pub execution_id: Id,
    pub created_at: Time,
}

#[derive(Serialize, JsonSchema)]
pub struct BaselineCreated {
    #[serde(flatten)]
    pub baseline: BaselineSummary,
    pub suite_id: Id,
    pub case_count: usize,
    #[schemars(description = "Cases left out because they did not pass.")]
    pub excluded: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct Regression {
    pub test_case_id: Id,
    pub name: String,
    pub step: String,
    #[serde(rename = "type")]
    pub kind: RegressionType,
    pub severity: Level,
    pub detail: String,
    pub expected: Value,
    pub actual: Value,
}

#[derive(Serialize, JsonSchema)]
pub struct RegressionReport {
    pub baseline_id: Id,
    pub execution_id: Id,
    pub regressed: bool,
    pub compared_cases: usize,
    pub regressed_cases: usize,
    #[schemars(description = "Most severe first.")]
    pub regressions: Vec<Regression>,
    #[schemars(description = "Baseline cases without a result in this execution.")]
    pub not_compared: Vec<String>,
    pub notes: Vec<String>,
}
