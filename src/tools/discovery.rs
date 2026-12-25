use rmcp::model::ToolAnnotations;

use super::read_only;
use super::registry::Registry;
use crate::db::{read, write};
use crate::error::Result;
use crate::models::Id;
use crate::schemas::{DiscoveryResult, EndpointFilters};
use crate::services::spec_fetcher::fetch_spec;
use crate::services::{discovery, endpoints};

arguments! {
    struct DiscoverApi {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        #[schemars(description = "Spec URL; defaults to the saved one or common locations")]
        spec_url: Option<String>,
    }

    struct RefreshSchema {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
    }

    struct ListEndpoints {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        filters: Option<EndpointFilters>,
    }

    struct OneEndpoint {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        #[schemars(description = "HTTP method, e.g. GET")]
        method: String,
        #[schemars(description = "Path as written in the spec, e.g. /users/{id}")]
        path: String,
    }
}

fn fetch(api_id: Id, urls: Vec<String>) -> Result<DiscoveryResult> {
    let (url, document) = fetch_spec(urls, |url| discovery::sign_in(api_id, url))?;
    write(|db| discovery::store_spec(db, api_id, url, document))
}

pub fn register(tools: &mut Registry) {
    let fetches = ToolAnnotations::new()
        .destructive(false)
        .idempotent(true)
        .open_world(true);
    tools.tool(
        "discover_api",
        "Discover an API's endpoints from its OpenAPI/Swagger document. If the document needs a \
         login, the API's configured auth is used.",
        fetches.clone(),
        |DiscoverApi { api_id, spec_url }| {
            fetch(
                api_id,
                read(|db| discovery::discovery_urls(db, api_id, spec_url.as_deref()))?,
            )
        },
    );
    tools.tool(
        "refresh_api_schema",
        "Fetch the API's spec again and report added, removed and changed endpoints.",
        fetches,
        |RefreshSchema { api_id }| {
            fetch(api_id, vec![read(|db| discovery::refresh_url(db, api_id))?])
        },
    );
    tools.tool(
        "list_endpoints",
        "List an API's endpoints, optionally filtered by method, tag or text.",
        read_only(),
        |ListEndpoints { api_id, filters }| {
            read(|db| endpoints::list_endpoints(db, api_id, filters.unwrap_or_default()))
        },
    );
    tools.tool(
        "inspect_endpoint",
        "Get one endpoint's parameters, security, content types and responses.",
        read_only(),
        |OneEndpoint {
             api_id,
             method,
             path,
         }| { read(|db| endpoints::inspect_endpoint(db, api_id, &method, &path)) },
    );
    tools.tool(
        "get_api_schema",
        "Get one endpoint's full request and response schemas.",
        read_only(),
        |OneEndpoint {
             api_id,
             method,
             path,
         }| { read(|db| endpoints::get_api_schema(db, api_id, &method, &path)) },
    );
}
