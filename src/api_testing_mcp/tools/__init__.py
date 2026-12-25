from fastmcp import FastMCP

from . import apis, discovery, environments


def register_tools(mcp: FastMCP) -> None:
    apis.register(mcp)
    environments.register(mcp)
    discovery.register(mcp)
