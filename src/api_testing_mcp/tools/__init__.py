from fastmcp import FastMCP

from . import (
    analysis,
    apis,
    discovery,
    environments,
    execution,
    export,
    runs,
    testing,
    validation,
)


def register_tools(mcp: FastMCP) -> None:
    apis.register(mcp)
    environments.register(mcp)
    discovery.register(mcp)
    execution.register(mcp)
    testing.register(mcp)
    runs.register(mcp)
    validation.register(mcp)
    analysis.register(mcp)
    export.register(mcp)
