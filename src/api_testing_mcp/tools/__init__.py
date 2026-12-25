from fastmcp import FastMCP

from . import apis, discovery, environments, execution, testing


def register_tools(mcp: FastMCP) -> None:
    apis.register(mcp)
    environments.register(mcp)
    discovery.register(mcp)
    execution.register(mcp)
    testing.register(mcp)
