use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::Serialize;

use super::EnvironmentInfo;
use crate::models::{Id, RunStatus, TestType, Time};

#[derive(Serialize, JsonSchema)]
pub struct Deleted {
    pub id: Id,
    pub name: String,
    #[schemars(description = "What went with it, by kind.")]
    pub also_deleted: BTreeMap<&'static str, i64>,
}

#[derive(Serialize, JsonSchema)]
pub struct EnvironmentUpdated {
    #[serde(flatten)]
    pub environment: EnvironmentInfo,
    pub secrets_removed: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct TestExecutionSummary {
    pub execution_id: Id,
    pub suite_id: Id,
    pub suite_name: String,
    pub environment: String,
    pub status: RunStatus,
    pub total: i64,
    pub passed: i64,
    pub failed: i64,
    pub started_at: Option<Time>,
    pub is_baseline: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct HistoryCleared {
    pub test_executions: usize,
    pub request_executions: usize,
    pub report_files: usize,
    #[schemars(description = "Old runs left in place because a baseline is built on them.")]
    pub kept_for_baselines: i64,
}

#[derive(Serialize, JsonSchema)]
pub struct PartlyTested {
    pub endpoint: String,
    pub test_cases: usize,
    pub missing_test_types: Vec<TestType>,
}

#[derive(Serialize, JsonSchema)]
pub struct CoverageReport {
    pub api_id: Id,
    pub endpoints: usize,
    pub tested: usize,
    pub coverage_percent: f64,
    pub untested: Vec<String>,
    pub partly_tested: Vec<PartlyTested>,
    #[schemars(description = "Endpoints with every test type that applies to them.")]
    pub fully_tested: Vec<String>,
    #[schemars(description = "Requests in saved tests that match nothing in the latest spec.")]
    pub not_in_spec: Vec<String>,
    #[schemars(description = "Entries left out because a list was too long.")]
    pub not_shown: usize,
}
