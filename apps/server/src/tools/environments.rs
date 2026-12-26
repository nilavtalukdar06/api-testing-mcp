use super::registry::Registry;
use super::{adds, destroys};
use crate::compat::text;
use crate::db::write;
use crate::models::Id;
use crate::schemas::{
    ApiDetails, EnvironmentInfo, EnvironmentUpdated, EnvironmentVariables, Strings,
    optional_strings,
};
use crate::services::environments::{self, NewVariable};

arguments! {
    struct RegisterEnvironment {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        #[schemars(description = "Environment name, e.g. dev or staging")]
        name: String,
        #[schemars(description = "Base http(s) URL for this environment")]
        base_url: String,
        #[schemars(description = "Variables such as tokens; stored encrypted as secrets")]
        #[serde(default)]
        #[schemars(schema_with = "optional_strings")]
        variables: Option<Strings>,
    }

    struct OneEnvironment {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        #[schemars(description = "ID of one of this API's environments")]
        environment_id: Id,
    }

    struct UpdateEnvironment {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        #[schemars(description = "ID of one of this API's environments")]
        environment_id: Id,
        name: Option<String>,
        base_url: Option<String>,
        #[schemars(description = "Needed when base_url moves to another server: true sends the stored credentials and secret variables there, false deletes them. Ask the user.")]
        keep_secrets: Option<bool>,
    }

    struct DeleteVariable {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        #[schemars(description = "Variable name")]
        name: String,
    }
}

pub fn new_variables(variables: Strings, is_secret: bool) -> Vec<NewVariable> {
    let variables = variables.into_iter();
    variables
        .map(|(key, value)| NewVariable {
            key,
            value: text(&value),
            is_secret,
        })
        .collect()
}

pub fn register(tools: &mut Registry) {
    tools.tool(
        "register_environment",
        "Register a dev/staging environment for an API. The first environment registered for an \
         API becomes its active one.",
        adds(),
        |RegisterEnvironment {
             api_id,
             name,
             base_url,
             variables,
         }| {
            let variables = new_variables(variables.unwrap_or_default(), true);
            write(|db| {
                let id =
                    environments::register_environment(db, api_id, &name, &base_url, &variables)?;
                EnvironmentInfo::load(db, id)
            })
        },
    );
    tools.tool(
        "switch_environment",
        "Switch an API's active environment.",
        adds().idempotent(true),
        |OneEnvironment {
             api_id,
             environment_id,
         }| {
            write(|db| {
                environments::switch_environment(db, api_id, environment_id)?;
                ApiDetails::load(db, api_id)
            })
        },
    );
    tools.tool(
        "update_environment",
        "Rename an environment or change its base URL.",
        destroys().idempotent(true),
        |UpdateEnvironment {
             api_id,
             environment_id,
             name,
             base_url,
             keep_secrets,
         }| {
            write(|db| {
                let secrets_removed = environments::update_environment(
                    db,
                    api_id,
                    environment_id,
                    name.as_deref(),
                    base_url.as_deref(),
                    keep_secrets,
                )?;
                let environment = EnvironmentInfo::load(db, environment_id)?;
                Ok(EnvironmentUpdated {
                    environment,
                    secrets_removed,
                })
            })
        },
    );
    tools.tool(
        "delete_environment",
        "Permanently delete an environment with its variables, auth, test executions and the \
         baselines made from them.",
        destroys(),
        |OneEnvironment {
             api_id,
             environment_id,
         }| { write(|db| environments::delete_environment(db, api_id, environment_id)) },
    );
    tools.tool(
        "delete_request_variable",
        "Delete a variable from an API's active environment.",
        destroys(),
        |DeleteVariable { api_id, name }| {
            write(|db| {
                let environment = environments::delete_variable(db, api_id, &name)?;
                EnvironmentVariables::new(db, &environment)
            })
        },
    );
}
