use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::AssertionDetail;

#[derive(Serialize, JsonSchema)]
#[schemars(description = "One way a response breaks a schema or the API's contract.")]
pub struct Violation {
    #[schemars(description = "Where in the response, e.g. body.items[0].id")]
    pub location: String,
    pub message: String,
    #[schemars(description = "The JSON Schema keyword or other rule that failed.")]
    pub rule: String,
}

#[derive(Serialize, JsonSchema)]
pub struct SchemaValidationResult {
    pub valid: bool,
    pub error_count: usize,
    pub errors: Vec<Violation>,
}

#[derive(Serialize, JsonSchema)]
pub struct AssertionReport {
    pub passed: bool,
    pub total: usize,
    pub failed: usize,
    pub results: Vec<AssertionDetail>,
}

#[derive(Clone, Copy, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Added,
    Removed,
    Changed,
    TypeChanged,
}

#[derive(Serialize, JsonSchema)]
pub struct Difference {
    pub path: String,
    pub change: Change,
    pub before: Value,
    pub after: Value,
}

#[derive(Serialize, JsonSchema)]
pub struct ComparisonResult {
    #[schemars(
        description = "Same status, headers and body, leaving aside ignored and volatile ones."
    )]
    pub identical: bool,
    pub status_codes: Vec<i64>,
    pub duration_ms: Vec<Option<i64>>,
    pub header_differences: Vec<Difference>,
    pub body_differences: Vec<Difference>,
    pub body_difference_count: usize,
    #[schemars(
        description = "A body was cut off when stored, so only the stored part was compared."
    )]
    pub truncated_bodies: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct ContractResult {
    pub valid: bool,
    #[schemars(description = "The spec operation the request matched.")]
    pub endpoint: Option<String>,
    pub status_code: i64,
    pub violations: Vec<Violation>,
    pub violation_count: usize,
    pub warnings: Vec<String>,
}
