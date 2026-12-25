use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::execution::{strings_schema, yes};
use super::{BaselineSummary, Params, Strings};
use crate::models::{Id, Level, Operator, Phase, TestType, Time};

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssertionSpec {
    #[schemars(description = "status, duration_ms, headers.<name> or body.<path>")]
    pub field: String,
    pub operator: Operator,
    #[serde(default)]
    pub expected: Value,
}

impl AssertionSpec {
    pub fn new(field: impl Into<String>, operator: Operator, expected: impl Into<Value>) -> Self {
        AssertionSpec {
            field: field.into(),
            operator,
            expected: expected.into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequestTemplate {
    pub method: String,
    #[schemars(description = "Path relative to the API's base URL")]
    pub url: String,
    #[serde(default)]
    #[schemars(schema_with = "strings_schema")]
    pub headers: Strings,
    #[serde(default)]
    pub params: Params,
    #[serde(default)]
    pub body: Value,
    #[serde(default = "yes")]
    pub use_auth: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StepSpec {
    pub name: String,
    #[serde(default)]
    pub endpoint_id: Option<Id>,
    pub request: RequestTemplate,
    #[schemars(description = "Variable name to response expression")]
    #[serde(default)]
    #[schemars(schema_with = "strings_schema")]
    pub extract: Strings,
    #[serde(default)]
    pub assertions: Vec<AssertionSpec>,
    #[serde(default)]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub timeout_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TestCaseSpec {
    pub api_id: Id,
    #[schemars(length(min = 1))]
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub test_type: TestType,
    #[serde(default = "medium")]
    pub priority: Level,
    #[schemars(
        description = "setup cases run first and share the values they extract with every test; cleanup cases always run last, with all extracted values"
    )]
    #[serde(default = "test")]
    pub phase: Phase,
    #[schemars(length(min = 1))]
    pub steps: Vec<StepSpec>,
}

fn medium() -> Level {
    Level::Medium
}

fn test() -> Phase {
    Phase::Test
}

pub const RETURNED_FIELDS: [&str; 5] = [
    "draft_id",
    "requires_variables",
    "test_case_id",
    "suite_id",
    "is_enabled",
];

#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum TestCaseInput {
    Draft(String),
    Spec(Box<TestCaseSpec>),
}

#[derive(Serialize, JsonSchema)]
#[schemars(description = "The fields of `TestCaseSpec` in a result.")]
pub struct TestCaseBody {
    pub api_id: Id,
    pub name: String,
    pub description: Option<String>,
    pub test_type: TestType,
    pub priority: Level,
    pub phase: Phase,
    pub steps: Vec<StepSpec>,
}

impl From<TestCaseSpec> for TestCaseBody {
    fn from(spec: TestCaseSpec) -> Self {
        TestCaseBody {
            api_id: spec.api_id,
            name: spec.name,
            description: spec.description,
            test_type: spec.test_type,
            priority: spec.priority,
            phase: spec.phase,
            steps: spec.steps,
        }
    }
}

#[derive(Serialize, JsonSchema)]
pub struct TestCaseDraft {
    #[serde(flatten)]
    pub case: TestCaseBody,
    pub draft_id: String,
    #[schemars(description = "Variables to set before this can run.")]
    pub requires_variables: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct TestCaseDetails {
    #[serde(flatten)]
    pub case: TestCaseBody,
    pub test_case_id: Id,
    pub suite_id: Id,
    pub is_enabled: bool,
    #[schemars(description = "Variables that neither the case nor the suite's setup provides.")]
    pub requires_variables: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct GeneratedTests {
    pub api_id: Id,
    pub test_cases: Vec<TestCaseDraft>,
    pub notes: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct TestCaseSummary {
    pub test_case_id: Id,
    pub name: String,
    pub test_type: TestType,
    pub priority: Level,
    pub phase: Phase,
    pub is_enabled: bool,
    pub step_count: usize,
}

#[derive(Serialize, JsonSchema)]
pub struct TestSuiteSummary {
    pub suite_id: Id,
    pub api_id: Id,
    pub name: String,
    pub description: Option<String>,
    pub test_case_count: usize,
    pub step_count: usize,
    pub test_types: IndexMap<TestType, usize>,
    pub test_cases: Vec<TestCaseSummary>,
    pub baselines: Vec<BaselineSummary>,
    pub created_at: Time,
}
