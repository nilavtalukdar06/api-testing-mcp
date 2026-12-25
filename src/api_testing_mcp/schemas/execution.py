from __future__ import annotations

import uuid
from datetime import datetime
from typing import Any

from pydantic import BaseModel, ConfigDict, Field

from ..models import Environment
from .environment import VariableInfo

QueryValue = str | int | float | bool | None
Params = dict[str, QueryValue | list[QueryValue]]


class RequestSpec(BaseModel):
    model_config = ConfigDict(extra="forbid")

    method: str = Field(description="HTTP method")
    url: str = Field(description="Absolute URL, or a path when api_id is given")
    headers: dict[str, str] | None = None
    params: Params | None = Field(None, description="Query parameters")
    body: Any = Field(None, description="Object or array sent as JSON; string as is")
    api_id: uuid.UUID | None = Field(
        None,
        description="Use this API's base URL, auth and {{variables}}",
    )
    use_auth: bool = Field(True, description="False sends without configured auth")


class ExecutionResult(BaseModel):
    execution_id: uuid.UUID
    environment: str | None
    method: str
    url: str
    status_code: int | None
    duration_ms: int | None
    error: str | None
    """Set when no complete response was received."""
    response_headers: dict[str, str]
    response_body: Any
    body_truncated: bool


class ExecutionDetails(ExecutionResult):
    api_id: uuid.UUID | None
    environment_id: uuid.UUID | None
    request_headers: dict[str, str]
    request_body: Any
    response_cookies: dict[str, str]
    created_at: datetime


class BatchItem(BaseModel):
    index: int
    result: ExecutionResult | None = None
    error: str | None = None
    """Why the request could not be sent at all."""


class EnvironmentVariables(BaseModel):
    api_id: uuid.UUID
    environment_id: uuid.UUID
    environment: str
    variables: list[VariableInfo]

    @classmethod
    def from_model(cls, environment: Environment) -> EnvironmentVariables:
        return cls(
            api_id=environment.api_id,
            environment_id=environment.id,
            environment=environment.name,
            variables=[
                VariableInfo(key=v.key, is_secret=v.is_secret)
                for v in sorted(environment.variables, key=lambda v: v.key)
            ],
        )


class AuthConfigured(BaseModel):
    api_id: uuid.UUID
    environment_id: uuid.UUID
    environment: str
    auth_type: str
