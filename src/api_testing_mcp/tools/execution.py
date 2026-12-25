"""Tools for executing HTTP requests."""

from __future__ import annotations

import uuid
from typing import Annotated, Any, Literal

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import (
    AuthConfigured,
    BatchItem,
    EnvironmentVariables,
    ExecutionDetails,
    ExecutionResult,
    Params,
    RequestSpec,
)
from ..services.apis import get_api
from ..services.environments import ensure_active_environment, upsert_variables
from ..services.execution import auth, extraction, records, runner
from .apis import ApiId

ExecutionId = Annotated[uuid.UUID, Field(description="ID of an executed request")]


def execute_request(
    method: Annotated[str, Field(description="HTTP method")],
    url: Annotated[
        str, Field(description="Absolute URL, or a path when api_id is given")
    ],
    headers: dict[str, str] | None = None,
    params: Annotated[Params | None, Field(description="Query parameters")] = None,
    body: Annotated[
        Any, Field(description="Object or array sent as JSON; string as is")
    ] = None,
    api_id: Annotated[
        uuid.UUID | None,
        Field(description="Use this API's base URL, auth and {{variables}}"),
    ] = None,
    use_auth: Annotated[
        bool, Field(description="False sends without configured auth")
    ] = True,
) -> ExecutionResult:
    """Send one HTTP request. Redirects are not followed."""
    return runner.run_request(
        RequestSpec(
            method=method,
            url=url,
            headers=headers,
            params=params,
            body=body,
            api_id=api_id,
            use_auth=use_auth,
        )
    )


def execute_batch_requests(
    requests: Annotated[list[RequestSpec], Field(min_length=1, max_length=50)],
) -> list[BatchItem]:
    """Send independent requests in parallel. Order of execution is not
    guaranteed; results are returned in the order given."""
    return runner.run_batch(requests)


def configure_auth(
    api_id: ApiId,
    auth_type: Literal["bearer", "api_key", "basic", "oauth2", "none"],
    credentials: Annotated[
        dict[str, Any],
        Field(
            description=(
                "bearer: {token, prefix?}. api_key: {key, name?, in?: header|query}. "
                "basic: {username, password}. oauth2 (client credentials): "
                "{token_url, client_id, client_secret, scope?, client_auth?: "
                "basic|body}. none: {}. Values may use {{variables}}."
            )
        ),
    ],
) -> AuthConfigured:
    """Set the authentication for an API's active environment, replacing any
    before it. Use auth_type "none" to remove it."""
    with get_session() as session:
        environment = ensure_active_environment(session, get_api(session, api_id))
        auth.save_profile(session, environment, auth_type, credentials)
        return AuthConfigured(
            api_id=api_id,
            environment_id=environment.id,
            environment=environment.name,
            auth_type=auth_type,
        )


def set_request_variables(
    api_id: ApiId,
    variables: Annotated[dict[str, str], Field(min_length=1)],
    secret: Annotated[
        bool, Field(description="Mask these values in output; false for plain IDs")
    ] = True,
) -> EnvironmentVariables:
    """Set variables on an API's active environment, for use as {{name}}."""
    with get_session() as session:
        environment = ensure_active_environment(session, get_api(session, api_id))
        upsert_variables(environment, variables, dict.fromkeys(variables, secret))
        session.flush()
        return EnvironmentVariables.from_model(environment)


def extract_response_variables(
    execution_id: ExecutionId,
    mappings: Annotated[
        dict[str, str],
        Field(
            description=(
                "Variable name to expression: status, headers.<name>, "
                "cookies.<name> or body.data.items[0].id"
            )
        ),
    ],
    secret: Annotated[
        bool | None,
        Field(description="Mask the values; by default guessed from the names"),
    ] = None,
) -> EnvironmentVariables:
    """Save values from a response, such as tokens and IDs, as variables of the
    environment the request used."""
    with get_session() as session:
        return EnvironmentVariables.from_model(
            extraction.extract_variables(session, execution_id, mappings, secret)
        )


def get_execution_details(execution_id: ExecutionId) -> ExecutionDetails:
    """Get the complete request and response of an execution. Known secrets are
    masked."""
    with get_session() as session:
        execution = records.get_execution(session, execution_id)
        return records.describe_execution(session, execution)


def register(mcp: FastMCP) -> None:
    sends = {"readOnlyHint": False, "destructiveHint": True, "openWorldHint": True}
    writes = {"destructiveHint": False, "idempotentHint": True, "openWorldHint": False}
    mcp.tool(execute_request, annotations=sends)
    mcp.tool(execute_batch_requests, annotations=sends)
    mcp.tool(configure_auth, annotations={**writes, "destructiveHint": True})
    mcp.tool(set_request_variables, annotations=writes)
    mcp.tool(extract_response_variables, annotations=writes)
    mcp.tool(
        get_execution_details,
        annotations={"readOnlyHint": True, "openWorldHint": False},
    )
