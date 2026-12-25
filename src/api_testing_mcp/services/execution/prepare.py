"""Turn a request description into exactly what will go on the wire."""

from __future__ import annotations

import json
import re
import uuid
from dataclasses import dataclass, field
from typing import Any
from urllib.parse import parse_qsl, urlencode

import httpx2
from fastmcp.exceptions import ToolError
from sqlalchemy.orm import Session

from ...models import Environment
from ...schemas import RequestSpec
from ...security import decrypt_value
from ..apis import get_api
from .auth import (
    ApiKeyCredentials,
    BasicCredentials,
    BearerCredentials,
    OAuth2Credentials,
    basic_header,
    find_profile,
    resolve_credentials,
    secret_values,
)
from .templating import substitute

METHOD = re.compile(r"[A-Z]+")


@dataclass
class PreparedRequest:
    api_id: uuid.UUID | None
    environment_id: uuid.UUID | None
    environment_name: str | None
    method: str
    url: str
    headers: dict[str, str]
    content: bytes | None
    body: Any
    """The body before encoding, for the execution record."""
    oauth2: OAuth2Credentials | None = None
    secrets: set[str] = field(default_factory=set)
    sensitive_headers: set[str] = field(default_factory=set)


def environment_variables(environment: Environment) -> tuple[dict[str, str], set[str]]:
    """Decrypted variables, and the subset of values that are secret."""
    values = {v.key: decrypt_value(v.value_encrypted) for v in environment.variables}
    secrets = {values[v.key] for v in environment.variables if v.is_secret}
    return values, secrets


def _has_header(headers: dict[str, str], name: str) -> bool:
    return any(key.lower() == name.lower() for key in headers)


def _query_value(value: Any) -> str:
    return str(value).lower() if isinstance(value, bool) else str(value)


def _add_query(url: str, params: list[tuple[str, str]]) -> str:
    if not params:
        return url
    url = url.partition("#")[0]  # Fragments are never sent.
    separator = "&" if "?" in url else "?"
    return f"{url}{separator}{urlencode(params)}"


def _require_same_origin(url: str, base_url: str) -> None:
    """Credentials and variables must only reach the environment's own server."""
    target, base = httpx2.URL(url), httpx2.URL(base_url)
    if (target.scheme, target.host, target.port) != (base.scheme, base.host, base.port):
        raise ToolError(
            f"With api_id, the URL must be on {base_url}. Use a relative path, "
            "or omit api_id to call another server without auth or variables."
        )


def _encode_body(body: Any, headers: dict[str, str]) -> bytes | None:
    if body is None:
        return None
    if isinstance(body, str):
        return body.encode()
    content_type = next(
        (v for k, v in headers.items() if k.lower() == "content-type"), None
    )
    if content_type and "x-www-form-urlencoded" in content_type.lower():
        if not isinstance(body, dict):
            raise ToolError("A form body must be an object")
        return urlencode(body, doseq=True).encode()
    if content_type is None:
        headers["Content-Type"] = "application/json"
    return json.dumps(body).encode()


def prepare_request(
    session: Session,
    spec: RequestSpec,
    *,
    environment: Environment | None = None,
    overrides: dict[str, str] | None = None,
) -> PreparedRequest:
    """`environment` replaces the API's active one; `overrides` are variables
    that take priority over the environment's."""
    method = spec.method.strip().upper()
    if not METHOD.fullmatch(method):
        raise ToolError(f"Invalid HTTP method {spec.method!r}")

    url = spec.url.strip()
    headers = dict(spec.headers or {})
    params = dict(spec.params or {})
    body = spec.body
    api = None
    variables: dict[str, str] = {}
    secrets: set[str] = set()

    if spec.api_id is not None:
        api = get_api(session, spec.api_id)
        environment = environment or api.default_environment
        if environment is not None:
            variables, secrets = environment_variables(environment)
        variables |= overrides or {}
        url = substitute(url, variables)
        headers = substitute(headers, variables)
        params = substitute(params, variables)
        body = substitute(body, variables)

    base_url = None
    if api is not None:
        base_url = environment.base_url if environment else api.base_url
        if not re.match(r"[A-Za-z][A-Za-z0-9+.-]*://", url):
            url = f"{base_url}/{url.lstrip('/')}"

    pairs = [
        (name, _query_value(item))
        for name, value in params.items()
        for item in (value if isinstance(value, list) else [value])
        if item is not None
    ]
    url = _add_query(url, pairs)

    try:
        parsed = httpx2.URL(url)
    except httpx2.InvalidURL as error:
        raise ToolError(f"Invalid URL: {error}") from error
    if parsed.scheme not in ("http", "https") or not parsed.host:
        raise ToolError("url must be an absolute http(s) URL, or relative with api_id")
    if parsed.userinfo:
        raise ToolError("url must not contain credentials; use configure_auth")
    if base_url is not None:
        _require_same_origin(url, base_url)

    prepared = PreparedRequest(
        api_id=api.id if api else None,
        environment_id=environment.id if environment else None,
        environment_name=environment.name if environment else None,
        method=method,
        url=url,
        headers=headers,
        content=None,
        body=body,
        secrets=secrets,
    )
    if spec.use_auth and environment is not None:
        _apply_auth(session, environment, variables, prepared)
    if not _has_header(headers, "User-Agent"):
        headers["User-Agent"] = "api-testing-mcp"
    prepared.content = _encode_body(body, headers)
    return prepared


def _apply_auth(
    session: Session,
    environment: Environment,
    variables: dict[str, str],
    prepared: PreparedRequest,
) -> None:
    """Add the configured credentials. Anything the caller set takes priority."""
    profile = find_profile(session, environment)
    if profile is None:
        return
    credentials = resolve_credentials(profile, variables)
    headers = prepared.headers
    prepared.secrets |= secret_values(credentials)

    if isinstance(credentials, ApiKeyCredentials):
        name = credentials.name
        if credentials.location == "header":
            prepared.sensitive_headers.add(name)
            if not _has_header(headers, name):
                headers[name] = credentials.key
        else:
            query = prepared.url.partition("#")[0].partition("?")[2]
            if name not in dict(parse_qsl(query, keep_blank_values=True)):
                prepared.url = _add_query(prepared.url, [(name, credentials.key)])
        return

    if _has_header(headers, "Authorization"):
        return
    if isinstance(credentials, BearerCredentials):
        headers["Authorization"] = f"{credentials.prefix} {credentials.token}".strip()
    elif isinstance(credentials, BasicCredentials):
        headers["Authorization"] = basic_header(
            credentials.username, credentials.password
        )
        prepared.secrets.add(headers["Authorization"].removeprefix("Basic "))
    elif isinstance(credentials, OAuth2Credentials):
        prepared.oauth2 = credentials  # The token is fetched when sending.
