use rusqlite::Connection;
use serde_json::{Map, Value};

use super::environments::new_variables;
use super::registry::{Arguments, Registry};
use super::{adds, destroys, read_only, sends};
use crate::db::{read, write};
use crate::error::Result;
use crate::models::{AuthType, Environment, Id};
use crate::schemas::{AuthConfigured, EnvironmentVariables, RequestSpec, Strings, strings_schema};
use crate::services::apis::get_api;
use crate::services::environments::{ensure_active_environment, upsert_variables};
use crate::services::execution::{auth, extraction, records, runner};

#[derive(Clone, Copy, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
enum AuthChoice {
    Bearer,
    ApiKey,
    Basic,
    #[serde(rename = "oauth2")]
    OAuth2,
    None,
}

impl AuthChoice {
    fn auth_type(self) -> Option<AuthType> {
        match self {
            AuthChoice::Bearer => Some(AuthType::Bearer),
            AuthChoice::ApiKey => Some(AuthType::ApiKey),
            AuthChoice::Basic => Some(AuthType::Basic),
            AuthChoice::OAuth2 => Some(AuthType::OAuth2),
            AuthChoice::None => None,
        }
    }
}

impl Arguments for RequestSpec {}

arguments! {
    struct ExecuteBatch {
        #[schemars(length(min = 1, max = 50))]
        requests: Vec<RequestSpec>,
    }

    struct ConfigureAuth {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        auth_type: AuthChoice,
        #[schemars(description = "bearer: {token, prefix?}. api_key: {key, name?, in?: header|query}. basic: {username, password}. oauth2 (client credentials): {token_url, client_id, client_secret, scope?, client_auth?: basic|body}. none: {}. Values may use {{variables}}.")]
        credentials: Map<String, Value>,
    }

    struct SetVariables {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        #[schemars(schema_with = "strings_schema", extend("minProperties" = 1))]
        variables: Strings,
        #[schemars(description = "Mask these values in output; false for plain IDs")]
        #[serde(default = "crate::schemas::yes")]
        secret: bool,
    }

    struct ExtractVariables {
        #[schemars(description = "ID of an executed request")]
        execution_id: Id,
        #[schemars(description = "Variable name to expression: status, headers.<name>, cookies.<name> or body.data.items[0].id")]
        #[schemars(schema_with = "strings_schema")]
        mappings: Strings,
        #[schemars(description = "Mask the values; by default guessed from the names")]
        secret: Option<bool>,
    }

    struct OneExecution {
        #[schemars(description = "ID of an executed request")]
        execution_id: Id,
    }
}

fn active_environment(db: &Connection, api_id: Id) -> Result<Environment> {
    ensure_active_environment(db, &get_api(db, api_id)?)
}

pub fn register(tools: &mut Registry) {
    tools.tool(
        "execute_request",
        "Send one HTTP request. Redirects are not followed.",
        sends(),
        |request: RequestSpec| runner::run_request(&request),
    );
    tools.list_tool(
        "execute_batch_requests",
        "Send independent requests in parallel. Order of execution is not guaranteed; results are \
         returned in the order given.",
        sends(),
        |ExecuteBatch { requests }| runner::run_batch(&requests),
    );
    tools.tool(
        "configure_auth",
        "Set the authentication for an API's active environment, replacing any before it. Use \
         auth_type \"none\" to remove it.",
        destroys().idempotent(true),
        |ConfigureAuth {
             api_id,
             auth_type,
             credentials,
         }| {
            let auth_type = auth_type.auth_type();
            write(|db| {
                let environment = active_environment(db, api_id)?;
                auth::save_profile(db, &environment, auth_type.map(|kind| (kind, &credentials)))?;
                Ok(AuthConfigured {
                    api_id,
                    environment_id: environment.id,
                    environment: environment.name,
                    auth_type: auth_type.map_or("none", AuthType::as_str),
                })
            })
        },
    );
    tools.tool(
        "set_request_variables",
        "Set variables on an API's active environment, for use as {{name}}.",
        adds().idempotent(true),
        |SetVariables {
             api_id,
             variables,
             secret,
         }| {
            write(|db| {
                let environment = active_environment(db, api_id)?;
                upsert_variables(db, environment.id, &new_variables(variables, secret))?;
                EnvironmentVariables::new(db, &environment)
            })
        },
    );
    tools.tool(
        "extract_response_variables",
        "Save values from a response, such as tokens and IDs, as variables of the environment the \
         request used.",
        adds().idempotent(true),
        |ExtractVariables {
             execution_id,
             mappings,
             secret,
         }| {
            write(|db| {
                let environment =
                    extraction::extract_variables(db, execution_id, &mappings, secret)?;
                EnvironmentVariables::new(db, &environment)
            })
        },
    );
    tools.tool(
        "get_execution_details",
        "Get the complete request and response of an execution. Known secrets are masked.",
        read_only(),
        |OneExecution { execution_id }| {
            read(|db| {
                let execution = records::get_execution(db, execution_id)?;
                records::describe_execution(db, execution, None)
            })
        },
    );
}
