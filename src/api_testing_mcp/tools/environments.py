"""Tools for managing an API's environments."""

from __future__ import annotations

import uuid
from typing import Annotated

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import (
    ApiDetails,
    Deleted,
    EnvironmentInfo,
    EnvironmentUpdated,
    EnvironmentVariables,
)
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


EnvironmentId = Annotated[
    uuid.UUID, Field(description="ID of one of this API's environments")
]


def update_environment(
    api_id: ApiId,
    environment_id: EnvironmentId,
    name: str | None = None,
    base_url: str | None = None,
    keep_secrets: Annotated[
        bool | None,
        Field(
            description=(
                "Needed when base_url moves to another server: true sends the stored "
                "credentials and secret variables there, false deletes them. Ask the "
                "user."
            )
        ),
    ] = None,
) -> EnvironmentUpdated:
    """Rename an environment or change its base URL."""
    with get_session() as session:
        environment, removed = service.update_environment(
            session, api_id, environment_id, name, base_url, keep_secrets
        )
        info = EnvironmentInfo.from_model(environment)
    return EnvironmentUpdated(**info.model_dump(), secrets_removed=removed)


def delete_environment(api_id: ApiId, environment_id: EnvironmentId) -> Deleted:
    """Permanently delete an environment with its variables, auth, test
    executions and the baselines made from them."""
    with get_session() as session:
        return service.delete_environment(session, api_id, environment_id)


def delete_request_variable(
    api_id: ApiId, name: Annotated[str, Field(description="Variable name")]
) -> EnvironmentVariables:
    """Delete a variable from an API's active environment."""
    with get_session() as session:
        return EnvironmentVariables.from_model(
            service.delete_variable(session, api_id, name)
        )


def switch_environment(
    api_id: ApiId,
    environment_id: EnvironmentId,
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
    destructive = {"destructiveHint": True, "openWorldHint": False}
    mcp.tool(update_environment, annotations={**destructive, "idempotentHint": True})
    mcp.tool(delete_environment, annotations=destructive)
    mcp.tool(delete_request_variable, annotations=destructive)
