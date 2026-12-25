"""Pull values out of a stored response and save them as variables.

Expressions: `status`, `headers.<name>`, `cookies.<name>`, or a path into the
JSON body such as `body.data.items[0].id` (`$.data` also means the body).
Quote keys that contain dots: `body["user.id"]`.
"""

from __future__ import annotations

import json
import re
import uuid
from typing import Any

from fastmcp.exceptions import ToolError
from sqlalchemy.orm import Session

from ...models import Environment
from ..apis import get_api
from ..environments import ensure_active_environment, upsert_variables
from .records import get_execution, load_payload

SEGMENT = re.compile(r"""\.?([^.\[\]]+)|\[(\d+)\]|\[(["'])(.*?)\3\]""")
SENSITIVE_NAME = re.compile(
    r"token|secret|passw|key|auth|cookie|session|credential|jwt", re.IGNORECASE
)


def path_segments(path: str) -> list[str | int]:
    segments: list[str | int] = []
    position = 0
    while position < len(path):
        match = SEGMENT.match(path, position)
        if not match:
            raise ToolError(f"Invalid path near {path[position:]!r}")
        name, index, _, quoted = match.groups()
        if index is not None:
            segments.append(int(index))
        else:
            segments.append(name if name is not None else quoted)
        position = match.end()
    return segments


def walk_path(node: Any, path: str) -> Any:
    for segment in path_segments(path):
        if isinstance(node, dict) and str(segment) in node:
            node = node[str(segment)]
        elif isinstance(node, list) and str(segment).isdigit() and int(segment) < len(node):
            node = node[int(segment)]
        else:
            raise ToolError(f"nothing at {segment!r}")
    return node


def extract_value(expression: str, status: int | None, response: dict) -> str:
    text = expression.strip()
    root = re.match(r"(status|headers|cookies|body|\$)(?=$|\.|\[)", text)
    if not root:
        raise ToolError("must start with status, headers, cookies, body or $")
    source, rest = root[1], text[root.end() :]

    if source == "status":
        if rest:
            raise ToolError("status has no fields")
        value = status
    elif source in ("headers", "cookies"):
        values = response[source]
        if source == "headers":  # Header names are case-insensitive.
            rest = rest.lower()
        value = walk_path(values, rest)
    else:
        if response["truncated"]:
            raise ToolError("the response body was truncated")
        try:
            document = json.loads(response["body"])
        except ValueError:
            if rest:
                raise ToolError("the response body is not JSON") from None
            document = response["body"]
        value = walk_path(document, rest)

    if value is None:
        raise ToolError("the value is missing or null")
    return value if isinstance(value, str) else json.dumps(value)


def extract_variables(
    session: Session,
    execution_id: uuid.UUID,
    mappings: dict[str, str],
    secret: bool | None = None,
) -> Environment:
    """Save every mapped value, or none if any expression fails."""
    execution = get_execution(session, execution_id)
    if execution.api_id is None:
        raise ToolError(
            "That request was sent without api_id, so there is nowhere to save "
            "variables"
        )
    if not mappings:
        raise ToolError("mappings must not be empty")
    response = load_payload(execution)["response"]

    values: dict[str, str] = {}
    is_secret: dict[str, bool] = {}
    for name, expression in mappings.items():
        try:
            values[name] = extract_value(expression, execution.status_code, response)
        except ToolError as error:
            raise ToolError(f"{name} ({expression}): {error}") from None
        is_secret[name] = (
            bool(SENSITIVE_NAME.search(f"{name} {expression}"))
            if secret is None
            else secret
        )

    environment = None
    if execution.environment_id:
        environment = session.get(Environment, execution.environment_id)
    if environment is None:
        api = get_api(session, execution.api_id)
        environment = ensure_active_environment(session, api)
        # Link it, so the values just saved are masked in this execution too.
        execution.environment_id = environment.id
    upsert_variables(environment, values, is_secret)
    session.flush()
    return environment
