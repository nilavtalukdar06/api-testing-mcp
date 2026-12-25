"""Tools for registering backend applications."""

from __future__ import annotations

import uuid
from typing import Annotated

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import ApiDetails, ApiSummary, UnregisteredApi
from ..services import apis as service

ApiId = Annotated[uuid.UUID, Field(description="ID of a registered API")]


def register_api(
    name: Annotated[str, Field(description="Unique name for the API")],
    base_url: Annotated[str, Field(description="Base http(s) URL of the backend")],
    spec_url: Annotated[
        str | None, Field(description="URL of its OpenAPI specification")
    ] = None,
) -> ApiDetails:
    """Register a backend application."""
    with get_session() as session:
        return ApiDetails.from_model(
            service.register_api(session, name, base_url, spec_url)
        )


def update_api(
    api_id: ApiId,
    name: str | None = None,
    base_url: Annotated[
        str | None,
        Field(description="Used only while the API has no active environment"),
    ] = None,
    spec_url: str | None = None,
    description: str | None = None,
) -> ApiDetails:
    """Change an API's name, URLs or description. Omitted fields stay as they
    are. To change where requests go, use update_environment."""
    with get_session() as session:
        return ApiDetails.from_model(
            service.update_api(session, api_id, name, base_url, spec_url, description)
        )


def unregister_api(api_id: ApiId) -> UnregisteredApi:
    """Permanently remove an API registration along with its environments,
    specs, test suites and execution history."""
    with get_session() as session:
        name, environments_removed = service.unregister_api(session, api_id)
    return UnregisteredApi(
        id=api_id, name=name, environments_removed=environments_removed
    )


def list_apis() -> list[ApiSummary]:
    """List registered APIs."""
    with get_session() as session:
        return [ApiSummary.from_model(api) for api in service.list_apis(session)]


def get_api_details(api_id: ApiId) -> ApiDetails:
    """Get an API's configuration, metadata and environments."""
    with get_session() as session:
        return ApiDetails.from_model(service.get_api(session, api_id))


def register(mcp: FastMCP) -> None:
    read_only = {"readOnlyHint": True, "openWorldHint": False}
    mcp.tool(register_api, annotations={"destructiveHint": False, "openWorldHint": False})
    mcp.tool(
        update_api,
        annotations={
            "destructiveHint": True, "idempotentHint": True, "openWorldHint": False
        },
    )
    mcp.tool(unregister_api, annotations={"destructiveHint": True, "openWorldHint": False})
    mcp.tool(list_apis, annotations=read_only)
    mcp.tool(get_api_details, annotations=read_only)
