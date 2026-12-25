"""Load an endpoint and everything needed to build requests for it."""

from __future__ import annotations

import uuid
from dataclasses import dataclass
from functools import cached_property
from typing import Any
from urllib.parse import urlsplit

from fastmcp.exceptions import ToolError
from sqlalchemy import select
from sqlalchemy.orm import Session

from ...models import Endpoint
from ..apis import get_api
from ..discovery import require_spec
from ..execution.auth import find_profile
from ..openapi import Operation, extract_operations, resolve_refs, security_schemes


@dataclass
class EndpointContext:
    api_id: uuid.UUID
    endpoint_id: uuid.UUID
    document: dict[str, Any]
    operation: Operation
    path_prefix: str
    """The spec's base path, when the base URL does not already include it."""
    secured: bool
    schemes: list[dict[str, Any]]

    @property
    def label(self) -> str:
        return f"{self.operation.method} {self.operation.path}"

    # Schemas are expanded only for the endpoints that cases are built from.

    def _expand(self, node: Any) -> Any:
        return resolve_refs(self.document, node)[0]

    @cached_property
    def parameters(self) -> list[dict[str, Any]]:
        return self._expand(self.operation.request_schema["parameters"])

    @cached_property
    def _body(self) -> dict[str, Any] | None:
        return self._expand(self.operation.request_schema["body"])

    @property
    def body_content(self) -> dict[str, Any]:
        return self._body["content"] if self._body else {}

    @cached_property
    def success_schema(self) -> dict[str, Any] | None:
        """Schema of the first 2xx response, unless too large to expand."""
        for status, response in sorted(self.operation.response_schema.items()):
            if status.startswith("2"):
                content = response["content"]
                schema = content.get("application/json") or next(
                    iter(content.values()), None
                )
                expanded, truncated = resolve_refs(self.document, schema)
                return None if truncated else expanded
        return None


def _spec_base_path(document: dict[str, Any]) -> str:
    if "swagger" in document:
        path = document.get("basePath") or ""
    else:
        servers = document.get("servers") or [{}]
        url = servers[0].get("url", "") if isinstance(servers[0], dict) else ""
        path = "" if "{" in url else urlsplit(url).path
    return f"/{path.strip('/')}" if path.strip("/") else ""


def load_contexts(session: Session, api_id: uuid.UUID) -> list[EndpointContext]:
    """Every endpoint in the API's latest spec."""
    spec = require_spec(session, api_id)
    api = get_api(session, api_id)
    document = spec.spec_document
    operations = extract_operations(document)
    environment = api.default_environment

    base_url = environment.base_url if environment else api.base_url
    prefix = _spec_base_path(document)
    if urlsplit(base_url).path.rstrip("/").endswith(prefix):
        prefix = ""

    schemes = security_schemes(document)
    # Many specs omit security entirely; configured auth is then the best hint.
    assume_secured = not schemes and bool(
        environment and find_profile(session, environment)
    )

    contexts = []
    endpoints = session.scalars(
        select(Endpoint)
        .where(Endpoint.api_spec_id == spec.id)
        .order_by(Endpoint.path, Endpoint.method)
    )
    for endpoint in endpoints:
        operation = operations.get((endpoint.method, endpoint.path))
        if operation is None:
            continue
        names = [
            name
            for requirement in operation.security or []
            if isinstance(requirement, dict)
            for name in requirement
        ]
        contexts.append(
            EndpointContext(
                api_id=api_id,
                endpoint_id=endpoint.id,
                document=document,
                operation=operation,
                path_prefix=prefix,
                # An explicit empty list or {} requirement means public.
                secured=assume_secured
                or bool(operation.security and {} not in operation.security),
                schemes=[schemes[n] for n in names if n in schemes],
            )
        )
    return contexts


def load_context(session: Session, endpoint_id: uuid.UUID) -> EndpointContext:
    endpoint = session.get(Endpoint, endpoint_id)
    if endpoint is None:
        raise ToolError(f"No endpoint with id {endpoint_id}")
    for context in load_contexts(session, endpoint.api_spec.api_id):
        operation = context.operation
        if (operation.method, operation.path) == (endpoint.method, endpoint.path):
            return context
    raise ToolError(
        f"{endpoint.method} {endpoint.path} is no longer in the API's latest spec"
    )


def select_contexts(
    contexts: list[EndpointContext], selectors: list[str]
) -> list[EndpointContext]:
    """Match each selector, an endpoint ID or "METHOD /path"."""
    by_key: dict[str, EndpointContext] = {}
    for context in contexts:
        by_key[str(context.endpoint_id)] = context
        by_key[context.label.lower()] = context
    selected = {}
    for selector in selectors:
        context = by_key.get(" ".join(selector.split()).lower())
        if context is None:
            raise ToolError(
                f"No endpoint {selector!r}; give an endpoint ID or 'METHOD /path'"
            )
        selected[context.endpoint_id] = context
    return list(selected.values())
