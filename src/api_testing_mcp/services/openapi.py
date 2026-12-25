"""Read operations out of OpenAPI 3.x and Swagger 2.0 documents.

Both formats are reduced to one shape. Schemas keep their `$ref`s; use
`resolve_refs` to expand them.
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Any
from urllib.parse import unquote

HTTP_METHODS = ("get", "put", "post", "delete", "options", "head", "patch", "trace")
MAX_REF_DEPTH = 40
MAX_EXPANDED_NODES = 10_000


@dataclass(frozen=True)
class Operation:
    method: str
    path: str
    operation_id: str | None
    summary: str | None
    description: str | None
    deprecated: bool
    tags: list[str]
    security: list[Any] | None
    request_schema: dict[str, Any]
    response_schema: dict[str, Any]


def _dict(value: Any) -> dict[str, Any]:
    return value if isinstance(value, dict) else {}


def _list(value: Any) -> list[Any]:
    return value if isinstance(value, list) else []


def _str(value: Any) -> str | None:
    return value if isinstance(value, str) else None


def _lookup(document: dict[str, Any], ref: str) -> Any:
    """Follow a local JSON pointer. Returns None for external or broken refs."""
    if not ref.startswith("#/"):
        return None
    node: Any = document
    for token in ref[2:].split("/"):
        token = unquote(token).replace("~1", "/").replace("~0", "~")
        if isinstance(node, dict):
            node = node.get(token)
        elif isinstance(node, list) and token.isdigit() and int(token) < len(node):
            node = node[int(token)]
        else:
            return None
    return node


def _deref(document: dict[str, Any], node: Any) -> dict[str, Any]:
    """Follow a chain of `$ref`s at the top of an object, not inside it."""
    seen: set[str] = set()
    while isinstance(node, dict) and isinstance(ref := node.get("$ref"), str):
        target = _lookup(document, ref)
        if ref in seen or target is None:
            break
        seen.add(ref)
        node = target
    return _dict(node)


def resolve_refs(document: dict[str, Any], node: Any) -> tuple[Any, bool]:
    """Expand local `$ref`s inside `node`.

    Recursive references stay as `$ref`. Returns (expanded, truncated), where
    truncated means a size or depth limit also left some `$ref`s unexpanded.
    """
    budget = MAX_EXPANDED_NODES
    truncated = False

    def walk(value: Any, stack: tuple[str, ...]) -> Any:
        nonlocal budget, truncated
        budget -= 1
        if isinstance(value, list):
            return [walk(item, stack) for item in value]
        if not isinstance(value, dict):
            return value
        ref = value.get("$ref")
        if not isinstance(ref, str):
            return {key: walk(item, stack) for key, item in value.items()}
        if ref in stack:
            return dict(value)
        if budget <= 0 or len(stack) >= MAX_REF_DEPTH:
            truncated = True
            return dict(value)
        target = _lookup(document, ref)
        if target is None:
            return dict(value)
        expanded = walk(target, (*stack, ref))
        siblings = {k: walk(v, stack) for k, v in value.items() if k != "$ref"}
        return {**expanded, **siblings} if isinstance(expanded, dict) else expanded

    return walk(node, ()), truncated


def extract_operations(document: dict[str, Any]) -> dict[tuple[str, str], Operation]:
    """All operations in the document, keyed by (METHOD, path)."""
    is_swagger = "swagger" in document
    operations: dict[tuple[str, str], Operation] = {}
    for path, raw_item in _dict(document.get("paths")).items():
        if not path.startswith("/"):
            continue
        item = _deref(document, raw_item)
        for method in HTTP_METHODS:
            raw = item.get(method)
            if not isinstance(raw, dict):
                continue
            parameters = _merge_parameters(document, item, raw)
            if is_swagger:
                request = _swagger_request(document, raw, parameters)
                responses = _swagger_responses(document, raw)
            else:
                request = _openapi_request(document, raw, parameters)
                responses = _openapi_responses(document, raw)
            security = raw.get("security", document.get("security"))
            operations[method.upper(), path] = Operation(
                method=method.upper(),
                path=path,
                operation_id=_str(raw.get("operationId")),
                summary=_str(raw.get("summary")),
                description=_str(raw.get("description")),
                deprecated=raw.get("deprecated") is True,
                tags=[tag for tag in _list(raw.get("tags")) if isinstance(tag, str)],
                security=security if isinstance(security, list) else None,
                request_schema=request,
                response_schema=responses,
            )
    return operations


def security_schemes(document: dict[str, Any]) -> dict[str, Any]:
    if "swagger" in document:
        return _dict(document.get("securityDefinitions"))
    return _dict(_dict(document.get("components")).get("securitySchemes"))


def operation_signature(document: dict[str, Any], operation: Operation) -> str:
    """A string that changes when the operation or anything it references does."""
    referenced: dict[str, Any] = {}
    pending: list[Any] = [operation.request_schema, operation.response_schema]
    while pending:
        node = pending.pop()
        if isinstance(node, list):
            pending.extend(node)
        elif isinstance(node, dict):
            ref = node.get("$ref")
            if isinstance(ref, str) and ref not in referenced:
                referenced[ref] = _lookup(document, ref)
                pending.append(referenced[ref])
            pending.extend(node.values())
    return json.dumps([vars(operation), referenced], sort_keys=True)


def _merge_parameters(
    document: dict[str, Any], path_item: dict[str, Any], operation: dict[str, Any]
) -> list[dict[str, Any]]:
    """Path-level parameters, overridden by the operation's own."""
    merged: dict[tuple[Any, Any], dict[str, Any]] = {}
    for raw in [
        *_list(path_item.get("parameters")),
        *_list(operation.get("parameters")),
    ]:
        parameter = _deref(document, raw)
        if "name" in parameter:
            merged[str(parameter["name"]), str(parameter.get("in"))] = parameter
    return list(merged.values())


def _parameter(parameter: dict[str, Any], schema: Any) -> dict[str, Any]:
    location = str(parameter.get("in"))
    return {
        "name": str(parameter["name"]),
        "in": location,
        "required": location == "path" or parameter.get("required") is True,
        "description": _str(parameter.get("description")),
        "schema": schema,
    }


def _content(raw: Any) -> dict[str, Any]:
    """OpenAPI 3 `content` map reduced to {media type: schema}."""
    return {media: _dict(body).get("schema") for media, body in _dict(raw).items()}


def _openapi_request(
    document: dict[str, Any],
    operation: dict[str, Any],
    parameters: list[dict[str, Any]],
) -> dict[str, Any]:
    body = _deref(document, operation.get("requestBody"))
    return {
        "parameters": [
            _parameter(p, p.get("schema", next(iter(_content(p.get("content")).values()), None)))
            for p in parameters
        ],
        "body": {
            "required": body.get("required") is True,
            "content": _content(body.get("content")),
        }
        if body
        else None,
    }


def _openapi_responses(
    document: dict[str, Any], operation: dict[str, Any]
) -> dict[str, Any]:
    responses = {}
    for status, raw in _dict(operation.get("responses")).items():
        if status.startswith("x-"):
            continue
        response = _deref(document, raw)
        responses[status] = {
            "description": _str(response.get("description")),
            "content": _content(response.get("content")),
        }
    return responses


def _swagger_schema(parameter: dict[str, Any]) -> dict[str, Any]:
    """Swagger 2 keeps non-body schema keywords on the parameter itself."""
    not_schema = {"name", "in", "required", "description", "schema", "allowEmptyValue"}
    return {k: v for k, v in parameter.items() if k not in not_schema}


def _media_types(document: dict[str, Any], operation: dict[str, Any], key: str) -> list[str]:
    declared = _list(operation.get(key)) or _list(document.get(key))
    return [str(media) for media in declared] or ["application/json"]


def _swagger_request(
    document: dict[str, Any],
    operation: dict[str, Any],
    parameters: list[dict[str, Any]],
) -> dict[str, Any]:
    body = None
    others = []
    form = []
    for parameter in parameters:
        if parameter.get("in") == "body":
            body = {
                "required": parameter.get("required") is True,
                "content": {
                    media: parameter.get("schema")
                    for media in _media_types(document, operation, "consumes")
                },
            }
        elif parameter.get("in") == "formData":
            form.append(parameter)
        else:
            others.append(_parameter(parameter, _swagger_schema(parameter)))

    if form:
        required = [str(p["name"]) for p in form if p.get("required") is True]
        schema: dict[str, Any] = {
            "type": "object",
            "properties": {str(p["name"]): _swagger_schema(p) for p in form},
        }
        if required:
            schema["required"] = required
        has_file = any(p.get("type") == "file" for p in form)
        declared = _media_types(document, operation, "consumes")
        media = next(
            (m for m in declared if "form" in m),
            "multipart/form-data" if has_file else "application/x-www-form-urlencoded",
        )
        body = {"required": bool(required), "content": {media: schema}}
    return {"parameters": others, "body": body}


def _swagger_responses(
    document: dict[str, Any], operation: dict[str, Any]
) -> dict[str, Any]:
    responses = {}
    for status, raw in _dict(operation.get("responses")).items():
        if status.startswith("x-"):
            continue
        response = _deref(document, raw)
        schema = response.get("schema")
        responses[status] = {
            "description": _str(response.get("description")),
            "content": {
                media: schema
                for media in _media_types(document, operation, "produces")
            }
            if schema is not None
            else {},
        }
    return responses
