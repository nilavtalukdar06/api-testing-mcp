use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::Serialize;

use crate::models::{Id, Level, RunStatus, TestType, Time};

#[derive(Serialize, JsonSchema)]
pub struct ExportedFile {
    pub path: String,
    pub content: String,
    #[schemars(description = "The file at `path` is always complete.")]
    pub content_truncated: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct PostmanExport {
    #[serde(flatten)]
    pub file: ExportedFile,
    pub suite_id: Id,
    pub request_count: usize,
    #[schemars(description = "Left empty in the collection, including every secret.")]
    pub variables_to_set: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
#[schemars(description = "The file made from a test run.")]
pub struct RunFile {
    pub execution_id: Id,
    pub format: &'static str,
    #[serde(flatten)]
    pub file: ExportedFile,
}

#[derive(Serialize, JsonSchema)]
pub struct Counts {
    pub total: i64,
    pub passed: i64,
    pub failed: i64,
    pub skipped: i64,
}

#[derive(Serialize, JsonSchema)]
pub struct ResponseTimes {
    pub average_ms: i64,
    pub p95_ms: i64,
    pub max_ms: i64,
}

#[derive(Serialize, JsonSchema)]
pub struct SlowRequest {
    pub test_case: String,
    pub step: String,
    pub duration_ms: i64,
}

#[derive(Serialize, JsonSchema)]
pub struct TestSummary {
    pub execution_id: Id,
    pub suite_name: String,
    pub environment: String,
    pub status: RunStatus,
    #[schemars(description = "`skipped` counts cases that were not run to the end.")]
    pub test_cases: Counts,
    #[schemars(description = "Percentage of the cases that finished.")]
    pub pass_rate: f64,
    pub steps: Counts,
    pub assertions: Counts,
    pub by_test_type: IndexMap<TestType, Counts>,
    pub by_priority: IndexMap<Level, Counts>,
    pub duration_ms: Option<i64>,
    pub response_times: Option<ResponseTimes>,
    pub slowest_requests: Vec<SlowRequest>,
    #[schemars(description = "By severity, from detect_regressions.")]
    pub regressions: IndexMap<Level, i64>,
    pub started_at: Option<Time>,
    pub completed_at: Option<Time>,
}
