use super::registry::{NoArguments, Registry};
use super::{adds, destroys, read_only};
use crate::db::{read, write};
use crate::models::Id;
use crate::schemas::{ApiDetails, ApiSummary, UnregisteredApi};
use crate::services::apis::{self, ApiChanges};

arguments! {
    struct RegisterApi {
        #[schemars(description = "Unique name for the API")]
        name: String,
        #[schemars(description = "Base http(s) URL of the backend")]
        base_url: String,
        #[schemars(description = "URL of its OpenAPI specification")]
        spec_url: Option<String>,
    }

    struct UpdateApi {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        name: Option<String>,
        #[schemars(description = "Used only while the API has no active environment")]
        base_url: Option<String>,
        spec_url: Option<String>,
        description: Option<String>,
    }

    struct OneApi {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
    }
}

pub fn register(tools: &mut Registry) {
    tools.tool(
        "register_api",
        "Register a backend application.",
        adds(),
        |RegisterApi {
             name,
             base_url,
             spec_url,
         }| {
            write(|db| {
                let id = apis::register_api(db, &name, &base_url, spec_url.as_deref())?;
                ApiDetails::load(db, id)
            })
        },
    );
    tools.tool(
        "update_api",
        "Change an API's name, URLs or description. Omitted fields stay as they are. To change \
         where requests go, use update_environment.",
        destroys().idempotent(true),
        |UpdateApi {
             api_id,
             name,
             base_url,
             spec_url,
             description,
         }| {
            write(|db| {
                let changes = ApiChanges {
                    name,
                    base_url,
                    spec_url,
                    description,
                };
                apis::update_api(db, api_id, changes)?;
                ApiDetails::load(db, api_id)
            })
        },
    );
    tools.tool(
        "unregister_api",
        "Permanently remove an API registration along with its environments, specs, test suites \
         and execution history.",
        destroys(),
        |OneApi { api_id }| {
            let (name, environments_removed) = write(|db| apis::unregister_api(db, api_id))?;
            Ok(UnregisteredApi {
                id: api_id,
                name,
                environments_removed,
            })
        },
    );
    tools.list_tool(
        "list_apis",
        "List registered APIs.",
        read_only(),
        |_: NoArguments| {
            read(|db| {
                apis::list_apis(db)?
                    .iter()
                    .map(|api| ApiSummary::new(db, api))
                    .collect()
            })
        },
    );
    tools.tool(
        "get_api_details",
        "Get an API's configuration, metadata and environments.",
        read_only(),
        |OneApi { api_id }| read(|db| ApiDetails::load(db, api_id)),
    );
}
