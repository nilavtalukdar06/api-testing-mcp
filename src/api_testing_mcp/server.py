from fastmcp import FastMCP

from .tools import register_tools


def create_server() -> FastMCP:
    mcp = FastMCP(
        name="api-testing-mcp",
        instructions=(
            "Register backend APIs and manage their environments. "
            "Use list_apis to find API IDs and get_api_details to find "
            "environment IDs."
        ),
    )
    register_tools(mcp)
    return mcp
