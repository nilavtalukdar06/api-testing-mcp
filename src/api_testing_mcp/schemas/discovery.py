from __future__ import annotations

import uuid
from typing import Any

from pydantic import BaseModel, ConfigDict, Field


class EndpointChanges(BaseModel):
    added: list[str]
    removed: list[str]
    modified: list[str]


class DiscoveryResult(BaseModel):
    api_id: uuid.UUID
    spec_id: uuid.UUID
    spec_url: str
    spec_format: str
    title: str | None
    version: str
    endpoint_count: int
    changed: bool
    """False when the document matches the version already stored."""
    changes: EndpointChanges | None
    """Differences from the previous version, if there was one."""


class EndpointFilters(BaseModel):
    model_config = ConfigDict(extra="forbid")

    method: str | None = Field(None, description="HTTP method, e.g. GET")
    tag: str | None = Field(None, description="OpenAPI tag")
    search: str | None = Field(
        None, description="Text to find in the path, summary or operation ID"
    )
    limit: int = Field(100, ge=1, le=500)
    offset: int = Field(0, ge=0)


class EndpointSummary(BaseModel):
    endpoint_id: uuid.UUID
    method: str
    path: str
    operation_id: str | None
    summary: str | None
    tags: list[str]


class EndpointList(BaseModel):
    total: int
    """Number of endpoints matching the filters, across all pages."""
    offset: int
    endpoints: list[EndpointSummary]


class ParameterInfo(BaseModel):
    name: str
    location: str
    required: bool
    description: str | None
    type: str | None


class ResponseInfo(BaseModel):
    status: str
    description: str | None
    content_types: list[str]


class EndpointDetails(BaseModel):
    endpoint_id: uuid.UUID
    method: str
    path: str
    operation_id: str | None
    summary: str | None
    description: str | None
    tags: list[str]
    deprecated: bool
    security: list[Any] | None
    security_schemes: dict[str, Any]
    parameters: list[ParameterInfo]
    request_body_required: bool
    request_content_types: list[str]
    responses: list[ResponseInfo]


class EndpointSchema(BaseModel):
    method: str
    path: str
    parameters: list[dict[str, Any]]
    request_body: dict[str, Any] | None
    responses: dict[str, Any]
    truncated: bool
    """True when size limits left some `$ref`s unexpanded."""
