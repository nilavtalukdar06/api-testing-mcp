"""Query the endpoints of an API's latest spec."""

from __future__ import annotations

import difflib
import uuid
from typing import Any

from fastmcp.exceptions import ToolError
from sqlalchemy import select
from sqlalchemy.orm import Session

from ..models import Endpoint
from ..schemas import (
    EndpointDetails,
    EndpointFilters,
    EndpointList,
    EndpointSchema,
    EndpointSummary,
    ParameterInfo,
    ResponseInfo,
)
from .discovery import require_spec
from .openapi import extract_operations, resolve_refs, security_schemes


def list_endpoints(
    session: Session, api_id: uuid.UUID, filters: EndpointFilters
) -> EndpointList:
    spec = require_spec(session, api_id)
    endpoints = session.scalars(
        select(Endpoint)
        .where(Endpoint.api_spec_id == spec.id)
        .order_by(Endpoint.path, Endpoint.method)
    )
    method = filters.method.upper() if filters.method else None
    tag = filters.tag.casefold() if filters.tag else None
    search = filters.search.casefold() if filters.search else None

    def matches(endpoint: Endpoint) -> bool:
        if method and endpoint.method != method:
            return False
        if tag and tag not in (t.casefold() for t in endpoint.tags or []):
            return False
        text = f"{endpoint.path} {endpoint.summary or ''} {endpoint.operation_id or ''}"
        return not search or search in text.casefold()

    found = [endpoint for endpoint in endpoints if matches(endpoint)]
    return EndpointList(
        total=len(found),
        offset=filters.offset,
        endpoints=[
            EndpointSummary(
                endpoint_id=e.id,
                method=e.method,
                path=e.path,
                operation_id=e.operation_id,
                summary=e.summary,
                tags=e.tags or [],
            )
            for e in found[filters.offset : filters.offset + filters.limit]
        ],
    )


def _find(session: Session, api_id: uuid.UUID, method: str, path: str):
    """Return (spec document, operation) for one endpoint."""
    document = require_spec(session, api_id).spec_document
    operations = extract_operations(document)
    method = method.strip().upper()
    path = "/" + path.strip().lstrip("/")
    other_slash = path.rstrip("/") if path.endswith("/") else f"{path}/"
    for candidate in (path, other_slash):
        if operation := operations.get((method, candidate)):
            return document, operation

    labels = [f"{m} {p}" for m, p in operations]
    close = difflib.get_close_matches(f"{method} {path}", labels, n=3, cutoff=0.5)
    hint = f" Did you mean: {', '.join(close)}?" if close else ""
    raise ToolError(f"No endpoint {method} {path}.{hint}")


def _type_name(document: dict[str, Any], schema: Any) -> str | None:
    if not isinstance(schema, dict):
        return None
    if "$ref" in schema:
        schema, _ = resolve_refs(document, schema)
    kind = schema.get("type")
    return str(kind) if kind else None


def inspect_endpoint(
    session: Session, api_id: uuid.UUID, method: str, path: str
) -> EndpointDetails:
    document, operation = _find(session, api_id, method, path)
    endpoint_id = session.scalar(
        select(Endpoint.id).where(
            Endpoint.api_spec_id == require_spec(session, api_id).id,
            Endpoint.method == operation.method,
            Endpoint.path == operation.path,
        )
    )
    request = operation.request_schema
    body = request["body"]
    schemes = security_schemes(document)
    used = {
        name
        for requirement in operation.security or []
        if isinstance(requirement, dict)
        for name in requirement
    }
    return EndpointDetails(
        endpoint_id=endpoint_id,
        method=operation.method,
        path=operation.path,
        operation_id=operation.operation_id,
        summary=operation.summary,
        description=operation.description,
        tags=operation.tags,
        deprecated=operation.deprecated,
        security=operation.security,
        security_schemes={name: schemes[name] for name in used if name in schemes},
        parameters=[
            ParameterInfo(
                name=p["name"],
                location=p["in"],
                required=p["required"],
                description=p["description"],
                type=_type_name(document, p["schema"]),
            )
            for p in request["parameters"]
        ],
        request_body_required=bool(body and body["required"]),
        request_content_types=list(body["content"]) if body else [],
        responses=[
            ResponseInfo(
                status=status,
                description=response["description"],
                content_types=list(response["content"]),
            )
            for status, response in operation.response_schema.items()
        ],
    )


def get_api_schema(
    session: Session, api_id: uuid.UUID, method: str, path: str
) -> EndpointSchema:
    document, operation = _find(session, api_id, method, path)
    # Each section gets its own size limit so a large request body cannot
    # leave the responses unexpanded.
    parameters, cut_parameters = resolve_refs(
        document, operation.request_schema["parameters"]
    )
    body, cut_body = resolve_refs(document, operation.request_schema["body"])
    responses = {}
    truncated = cut_parameters or cut_body
    for status, response in operation.response_schema.items():
        responses[status], cut = resolve_refs(document, response)
        truncated = truncated or cut
    return EndpointSchema(
        method=operation.method,
        path=operation.path,
        parameters=parameters,
        request_body=body,
        responses=responses,
        truncated=truncated,
    )
