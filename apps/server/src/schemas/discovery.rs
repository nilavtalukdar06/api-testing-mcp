use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::models::Id;

#[derive(Serialize, JsonSchema)]
pub struct EndpointChanges {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub modified: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct DiscoveryResult {
    pub api_id: Id,
    pub spec_id: Id,
    pub spec_url: String,
    pub spec_format: String,
    pub title: Option<String>,
    pub version: String,
    pub endpoint_count: usize,
    #[schemars(description = "False when the document matches the version already stored.")]
    pub changed: bool,
    #[schemars(description = "Differences from the previous version, if there was one.")]
    pub changes: Option<EndpointChanges>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct EndpointFilters {
    #[schemars(description = "HTTP method, e.g. GET")]
    pub method: Option<String>,
    #[schemars(description = "OpenAPI tag")]
    pub tag: Option<String>,
    #[schemars(description = "Text to find in the path, summary or operation ID")]
    pub search: Option<String>,
    #[schemars(range(min = 1, max = 500))]
    pub limit: i64,
    #[schemars(range(min = 0))]
    pub offset: i64,
}

impl Default for EndpointFilters {
    fn default() -> Self {
        EndpointFilters {
            method: None,
            tag: None,
            search: None,
            limit: 100,
            offset: 0,
        }
    }
}

#[derive(Serialize, JsonSchema)]
pub struct EndpointSummary {
    pub endpoint_id: Id,
    pub method: String,
    pub path: String,
    pub operation_id: Option<String>,
    pub summary: Option<String>,
    pub tags: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct EndpointList {
    #[schemars(description = "Number of endpoints matching the filters, across all pages.")]
    pub total: usize,
    pub offset: i64,
    pub endpoints: Vec<EndpointSummary>,
}

#[derive(Serialize, JsonSchema)]
pub struct ParameterInfo {
    pub name: String,
    pub location: String,
    pub required: bool,
    pub description: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct ResponseInfo {
    pub status: String,
    pub description: Option<String>,
    pub content_types: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct EndpointDetails {
    pub endpoint_id: Id,
    pub method: String,
    pub path: String,
    pub operation_id: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub deprecated: bool,
    pub security: Option<Vec<Value>>,
    pub security_schemes: Map<String, Value>,
    pub parameters: Vec<ParameterInfo>,
    pub request_body_required: bool,
    pub request_content_types: Vec<String>,
    pub responses: Vec<ResponseInfo>,
}

#[derive(Serialize, JsonSchema)]
pub struct EndpointSchema {
    pub method: String,
    pub path: String,
    pub parameters: Value,
    pub request_body: Value,
    pub responses: Map<String, Value>,
    #[schemars(description = "True when size limits left some `$ref`s unexpanded.")]
    pub truncated: bool,
}
