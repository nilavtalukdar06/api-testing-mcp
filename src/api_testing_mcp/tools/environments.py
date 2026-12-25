"""Tools for managing an API's environments."""

from __future__ import annotations

import uuid
from typing import Annotated

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import ApiDetails, EnvironmentInfo
from ..services import environments as service
from .apis import ApiId


def register_environment(
    api_id: ApiId,
    name: Annotated[str, Field(description="Environment name, e.g. dev or staging")],
    base_url: Annotated[str, Field(description="Base http(s) URL for this environment")],
    variables: Annotated[
        dict[str, str] | None,
        Field(description="Variables such as tokens; stored encrypted as secrets"),
    ] = None,
) -> EnvironmentInfo:
    """Register a dev/staging environment for an API. The first environment
    registered for an API becomes its active one."""
    with get_session() as session:
        return EnvironmentInfo.from_model(
            service.register_environment(session, api_id, name, base_url, variables)
        )


def switch_environment(
    api_id: ApiId,
    environment_id: Annotated[
        uuid.UUID, Field(description="ID of one of this API's environments")
    ],
) -> ApiDetails:
    """Switch an API's active environment."""
    with get_session() as session:
        return ApiDetails.from_model(
            service.switch_environment(session, api_id, environment_id)
        )


def register(mcp: FastMCP) -> None:
    mcp.tool(register_environment, annotations={"destructiveHint": False, "openWorldHint": False})
    mcp.tool(
        switch_environment,
        annotations={
            "destructiveHint": False,
            "idempotentHint": True,
            "openWorldHint": False,
        },
    )
