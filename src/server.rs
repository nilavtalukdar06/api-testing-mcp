use std::sync::{Arc, OnceLock};

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, ErrorData, Implementation, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ServerHandler, ServiceExt};
use tokio::runtime::Handle;

use crate::error::{Error, Result};
use crate::tools::register_tools;
use crate::tools::registry::{Registry, failure};

const INSTRUCTIONS: &str = "Test backend APIs: register one, discover its endpoints, generate and \
    save tests, run them, then analyze failures and compare runs with a baseline. Use list_apis \
    to find API IDs, get_api_details for environment IDs and list_test_suites for suite and test \
    case IDs. Run discover_api before the endpoint and generation tools. Pass api_id when \
    executing requests to use stored auth and {{variables}}.";

static NETWORK: OnceLock<Handle> = OnceLock::new();

pub fn network() -> &'static Handle {
    NETWORK.get().expect("the server is running")
}

pub fn run() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    NETWORK.get_or_init(|| runtime.handle().clone());
    let result = runtime.block_on(async {
        let service = Server::new().serve(rmcp::transport::stdio()).await;
        match service {
            Ok(service) => service
                .waiting()
                .await
                .map(|_| ())
                .map_err(|error| error.to_string()),
            Err(rmcp::service::ServerInitializeError::ConnectionClosed(_)) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    });
    std::mem::forget(runtime);
    result.map_err(Error::Internal)
}

struct Server {
    tools: Arc<Registry>,
}

impl Server {
    fn new() -> Self {
        let tools = register_tools();
        Server {
            tools: Arc::new(tools),
        }
    }
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "api-testing-mcp",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> std::result::Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.definitions()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> std::result::Result<CallToolResponse, ErrorData> {
        let tools = self.tools.clone();
        let call = tokio::task::spawn_blocking(move || {
            tools.call(&request.name, request.arguments.unwrap_or_default())
        });
        let result = call
            .await
            .unwrap_or_else(|_| failure("The tool failed unexpectedly".into()));
        Ok(CallToolResponse::Complete(result))
    }
}
