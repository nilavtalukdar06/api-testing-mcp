from fastmcp import FastMCP

from .tools import register_tools


def create_server() -> FastMCP:
    mcp = FastMCP(
        name="api-testing-mcp",
        instructions=(
            "Register backend APIs, manage their environments, explore their "
            "endpoints, send requests to them, generate tests, run them, validate responses, analyze failures and detect regressions. Use list_apis to find API IDs, get_api_details "
            "to find environment IDs, and discover_api before the endpoint "
            "tools. Pass api_id when executing requests to use stored auth and "
            "{{variables}}."
        ),
    )
    register_tools(mcp)
    return mcp
