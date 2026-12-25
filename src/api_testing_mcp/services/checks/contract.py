"""Check a response against the API's OpenAPI/Swagger document."""

from __future__ import annotations

import re
import uuid
from typing import Any
from urllib.parse import unquote, urlsplit

from fastmcp.exceptions import ToolError
from jsonschema import Draft4Validator, Draft202012Validator
from sqlalchemy.orm import Session

from ...models import Environment
from ...schemas import ContractResult, Violation
from ..apis import get_api
from ..discovery import require_spec
from ..generation.context import spec_base_path
from ..openapi import Operation, extract_operations
from .json_schema import build_validator, validation_errors
from .responses import StoredResponse, load_response

# Values under these keys are data, not subschemas.
DATA_KEYS = {"example", "examples", "default", "enum", "const"}


def match_operation(
    operations: dict[tuple[str, str], Operation], method: str, paths: list[str]
) -> Operation | None:
    """The operation whose path template fits, preferring literal segments."""
    for path in paths:
        segments = path.rstrip("/").split("/")
        best: tuple[int, Operation] | None = None
        for (operation_method, template), operation in operations.items():
            parts = template.rstrip("/").split("/")
            if operation_method != method or len(parts) != len(segments):
                continue
            literals = 0
            for part, segment in zip(parts, segments):
                if part == segment:
                    literals += 1
                    continue
                pattern = ".+".join(map(re.escape, re.split(r"\{[^{}]*\}", part)))
                if "{" not in part or not re.fullmatch(pattern, segment):
                    break
            else:
                if best is None or literals > best[0]:
                    best = literals, operation
        if best:
            return best[1]
    return None


def candidate_paths(url: str, base_urls: list[str], spec_base: str) -> list[str]:
    """The URL's path as the spec might write it, most specific first."""
    path = unquote(urlsplit(url).path) or "/"
    prefixes = [urlsplit(base).path.rstrip("/") for base in base_urls]

    def strip(value: str, prefix: str) -> str:
        if prefix and (value == prefix or value.startswith(f"{prefix}/")):
            return value[len(prefix) :] or "/"
        return value

    stripped = [strip(path, prefix) for prefix in prefixes]
    candidates = [strip(p, spec_base) for p in [*stripped, path]] + stripped + [path]
    return list(dict.fromkeys(candidates))


def to_json_schema(node: Any) -> Any:
    """Rewrite OpenAPI 3.0 and Swagger 2 keywords for validating a response."""
    if isinstance(node, list):
        return [to_json_schema(item) for item in node]
    if not isinstance(node, dict):
        return node
    result = {
        key: value if key in DATA_KEYS else to_json_schema(value)
        for key, value in node.items()
    }
    properties = result.get("properties")
    if isinstance(properties, dict) and isinstance(result.get("required"), list):
        # Write-only properties are required of requests, not responses.
        required = [
            name
            for name in result["required"]
            if not (isinstance(p := properties.get(name), dict) and p.get("writeOnly") is True)
        ]
        if required:
            result["required"] = required
        else:
            del result["required"]
    if result.get("nullable") is True or result.get("x-nullable") is True:
        result.pop("nullable", None)
        result.pop("x-nullable", None)
        return {"anyOf": [result, {"type": "null"}]}
    return result


def _schema_violations(
    document: dict[str, Any], schema: dict[str, Any], response: StoredResponse, body: Any
) -> tuple[int, list[Violation]]:
    modern = str(document.get("openapi", "")).startswith("3.1")
    convert = (lambda node: node) if modern else to_json_schema
    # References such as #/components/schemas/X resolve against the root, so
    # the schema is wrapped together with the sections they point into.
    root: dict[str, Any] = {"allOf": [convert(schema)]}
    if "components" in document:
        components = document["components"]
        schemas = components.get("schemas", {})
        root["components"] = {
            **components,
            "schemas": {name: convert(s) for name, s in schemas.items()},
        }
    if "definitions" in document:
        root["definitions"] = {
            name: convert(s) for name, s in document["definitions"].items()
        }

    validator = build_validator(root, Draft202012Validator if modern else Draft4Validator)
    count, errors = validation_errors(validator, body, response.show)
    return count, [
        Violation(location=location, message=message, rule=rule)
        for location, message, rule in errors
    ]


def _documented_response(
    responses: dict[str, Any], status: int
) -> dict[str, Any] | None:
    for key in (str(status), f"{status // 100}XX", f"{status // 100}xx", "default"):
        if key in responses:
            return responses[key]
    return None


def _media_matches(documented: str, actual: str) -> bool:
    kind, _, subtype = documented.split(";")[0].strip().lower().partition("/")
    actual_kind, _, actual_subtype = actual.partition("/")
    return kind in ("*", actual_kind) and subtype in ("*", actual_subtype)


def validate_contract(
    session: Session, api_id: uuid.UUID, execution_id: uuid.UUID
) -> ContractResult:
    api = get_api(session, api_id)
    response = load_response(session, execution_id)
    execution = response.execution
    if execution.api_id not in (None, api.id):
        raise ToolError("That execution belongs to a different API")
    document = require_spec(session, api_id).spec_document

    environment = (
        session.get(Environment, execution.environment_id)
        if execution.environment_id
        else api.default_environment
    )
    base_urls = [environment.base_url] if environment else []
    paths = candidate_paths(
        execution.url, [*base_urls, api.base_url], spec_base_path(document)
    )
    operation = match_operation(extract_operations(document), execution.method, paths)

    status = response.outcome.status_code
    violations: list[Violation] = []
    warnings: list[str] = []
    count = 0

    def violate(location: str, rule: str, message: str) -> None:
        violations.append(Violation(location=location, message=message, rule=rule))

    def result() -> ContractResult:
        return ContractResult(
            valid=not violations,
            endpoint=f"{operation.method} {operation.path}" if operation else None,
            status_code=status,
            violations=violations,
            violation_count=max(count, len(violations)),
            warnings=warnings,
        )

    if operation is None:
        violate("request", "endpoint", f"The spec has no {execution.method} {paths[0]}")
        return result()

    documented = _documented_response(operation.response_schema, status)
    if documented is None:
        listed = ", ".join(operation.response_schema) or "none"
        violate("status", "status", f"Status {status} is not documented (listed: {listed})")
        return result()

    content = documented["content"]
    headers = {k.lower(): v for k, v in response.outcome.headers.items()}
    media = headers.get("content-type", "").split(";")[0].strip().lower()
    body = response.outcome.body
    if execution.method == "HEAD":
        return result()
    if not content:
        if body:
            warnings.append(f"The spec describes no body for {status}, but one was sent")
        return result()
    if not body:
        violate("body", "body", "The spec describes a body, but none was sent")
        return result()

    key = next((k for k in content if _media_matches(k, media)), None)
    if key is None:
        violate(
            "headers.content-type",
            "content-type",
            f"Got {media or 'no content type'}; documented: {', '.join(content)}",
        )
        return result()

    schema = content[key]
    if not schema or schema.get("type") == "file":
        warnings.append("The spec gives no schema for this body, so it was not checked")
    elif "json" not in media:
        warnings.append(f"Bodies of type {media} are not checked against the schema")
    elif response.outcome.truncated:
        warnings.append("The stored body was truncated, so it was not checked")
    else:
        try:
            parsed = response.require_json()
        except ValueError:
            violate("body", "json", "The body is declared as JSON but does not parse")
        else:
            count, found = _schema_violations(document, schema, response, parsed)
            violations.extend(found)
    return result()
