use std::borrow::Cow;

use rusqlite::Connection;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{VariableInfo, variable_infos};
use crate::error::Result;
use crate::models::{Environment, Id, Time};

pub type Strings = Map<String, Value>;

pub fn strings_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": "object", "additionalProperties": {"type": "string"}})
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Params(pub Map<String, Value>);

impl JsonSchema for Params {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "Params".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "object",
            "additionalProperties": {"anyOf": [
                {"type": "string"},
                {"type": "integer"},
                {"type": "number"},
                {"type": "boolean"},
                {"type": "array", "items": {"anyOf": [
                    {"type": "string"},
                    {"type": "integer"},
                    {"type": "number"},
                    {"type": "boolean"},
                    {"type": "null"}
                ]}},
                {"type": "null"}
            ]}
        })
    }
}

pub fn yes() -> bool {
    true
}

pub fn optional_strings(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"type": ["object", "null"], "additionalProperties": {"type": "string"}})
}

#[derive(Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct RequestSpec {
    #[schemars(description = "HTTP method")]
    pub method: String,
    #[schemars(description = "Absolute URL, or a path when api_id is given")]
    pub url: String,
    #[serde(default)]
    #[schemars(schema_with = "optional_strings")]
    pub headers: Option<Strings>,
    #[schemars(description = "Query parameters")]
    #[serde(default)]
    pub params: Option<Params>,
    #[schemars(description = "Object or array sent as JSON; string as is")]
    #[serde(default)]
    pub body: Value,
    #[schemars(description = "Use this API's base URL, auth and {{variables}}")]
    #[serde(default)]
    pub api_id: Option<Id>,
    #[schemars(description = "False sends without configured auth")]
    #[serde(default = "yes")]
    pub use_auth: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct ExecutionResult {
    pub execution_id: Id,
    pub environment: Option<String>,
    pub method: String,
    pub url: String,
    pub status_code: Option<i64>,
    pub duration_ms: Option<i64>,
    #[schemars(description = "Set when no complete response was received.")]
    pub error: Option<String>,
    pub response_headers: Value,
    pub response_body: Value,
    pub body_truncated: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct ExecutionDetails {
    #[serde(flatten)]
    pub result: ExecutionResult,
    pub api_id: Option<Id>,
    pub environment_id: Option<Id>,
    pub request_headers: Value,
    pub request_body: Value,
    pub response_cookies: Value,
    pub created_at: Time,
}

#[derive(Serialize, JsonSchema)]
pub struct BatchItem {
    pub index: usize,
    pub result: Option<ExecutionResult>,
    #[schemars(description = "Why the request could not be sent at all.")]
    pub error: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct EnvironmentVariables {
    api_id: Id,
    environment_id: Id,
    environment: String,
    variables: Vec<VariableInfo>,
}

impl EnvironmentVariables {
    pub fn new(db: &Connection, environment: &Environment) -> Result<Self> {
        Ok(EnvironmentVariables {
            api_id: environment.api_id,
            environment_id: environment.id,
            environment: environment.name.clone(),
            variables: variable_infos(db, environment)?,
        })
    }
}

#[derive(Serialize, JsonSchema)]
pub struct AuthConfigured {
    pub api_id: Id,
    pub environment_id: Id,
    pub environment: String,
    pub auth_type: &'static str,
}
