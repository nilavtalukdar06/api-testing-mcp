"""Tools for understanding a backend's API surface."""

from __future__ import annotations

from functools import partial
from typing import Annotated

from fastmcp import FastMCP
from pydantic import Field

from ..db import get_session
from ..schemas import (
    DiscoveryResult,
    EndpointDetails,
    EndpointFilters,
    EndpointList,
    EndpointSchema,
)
from ..services import discovery, endpoints
from ..services.spec_fetcher import fetch_spec
from .apis import ApiId

Method = Annotated[str, Field(description="HTTP method, e.g. GET")]
Path = Annotated[str, Field(description="Path as written in the spec, e.g. /users/{id}")]


def discover_api(
    api_id: ApiId,
    spec_url: Annotated[
        str | None,
        Field(description="Spec URL; defaults to the saved one or common locations"),
    ] = None,
) -> DiscoveryResult:
    """Discover an API's endpoints from its OpenAPI/Swagger document.
    If the document needs a login, the API's configured auth is used."""
    with get_session() as session:
        urls = discovery.discovery_urls(session, api_id, spec_url)
    url, document = fetch_spec(urls, partial(discovery.sign_in, api_id))
    with get_session() as session:
        return discovery.store_spec(session, api_id, url, document)


def refresh_api_schema(api_id: ApiId) -> DiscoveryResult:
    """Fetch the API's spec again and report added, removed and changed
    endpoints."""
    with get_session() as session:
        url = discovery.refresh_url(session, api_id)
    url, document = fetch_spec([url], partial(discovery.sign_in, api_id))
    with get_session() as session:
        return discovery.store_spec(session, api_id, url, document)


def list_endpoints(
    api_id: ApiId, filters: EndpointFilters | None = None
) -> EndpointList:
    """List an API's endpoints, optionally filtered by method, tag or text."""
    with get_session() as session:
        return endpoints.list_endpoints(session, api_id, filters or EndpointFilters())


def inspect_endpoint(api_id: ApiId, method: Method, path: Path) -> EndpointDetails:
    """Get one endpoint's parameters, security, content types and responses."""
    with get_session() as session:
        return endpoints.inspect_endpoint(session, api_id, method, path)


def get_api_schema(api_id: ApiId, method: Method, path: Path) -> EndpointSchema:
    """Get one endpoint's full request and response schemas."""
    with get_session() as session:
        return endpoints.get_api_schema(session, api_id, method, path)


def register(mcp: FastMCP) -> None:
    fetches = {"destructiveHint": False, "idempotentHint": True, "openWorldHint": True}
    read_only = {"readOnlyHint": True, "openWorldHint": False}
    mcp.tool(discover_api, annotations=fetches)
    mcp.tool(refresh_api_schema, annotations=fetches)
    mcp.tool(list_endpoints, annotations=read_only)
    mcp.tool(inspect_endpoint, annotations=read_only)
    mcp.tool(get_api_schema, annotations=read_only)
