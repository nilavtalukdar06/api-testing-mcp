from fastmcp import FastMCP

from .tools import register_tools


def create_server() -> FastMCP:
    mcp = FastMCP(
        name="api-testing-mcp",
        instructions=(
            "Test backend APIs: register one, discover its endpoints, generate and "
            "save tests, run them, then analyze failures and compare runs with a "
            "baseline. Use list_apis to find API IDs, get_api_details for "
            "environment IDs and list_test_suites for suite and test case IDs. "
            "Run discover_api before the endpoint and generation tools. Pass "
            "api_id when executing requests to use stored auth and {{variables}}."
        ),
    )
    register_tools(mcp)
    return mcp
