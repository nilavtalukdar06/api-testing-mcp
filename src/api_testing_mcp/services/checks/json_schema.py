"""Validate data against a JSON Schema."""

from __future__ import annotations

import re
from collections.abc import Callable
from typing import Any

import referencing
from fastmcp.exceptions import ToolError
from jsonschema import Draft4Validator, Draft202012Validator, FormatChecker
from jsonschema import exceptions as schema_exceptions
from jsonschema.protocols import Validator
from jsonschema.validators import validator_for

MAX_ERRORS = 20


def body_location(path: Any) -> str:
    location = "body"
    for part in path:
        if isinstance(part, int):
            location += f"[{part}]"
        elif re.fullmatch(r"[A-Za-z_][A-Za-z0-9_-]*", part):
            location += f".{part}"
        else:
            location += f'["{part}"]'
    return location


def _closest(error: schema_exceptions.ValidationError) -> Any:
    """"Not valid under any of the given schemas" says little, so find the
    complaint of the branch most likely intended."""
    if error.validator not in ("anyOf", "oneOf"):
        return error
    # For "X or null", what is wrong with X is the useful part.
    if error.validator_value[-1:] == [{"type": "null"}]:
        branch = [e for e in error.context if e.relative_schema_path[0] == 0]
        if branch:
            return _closest(schema_exceptions.best_match(branch))
    return schema_exceptions.best_match([error])


def build_validator(
    schema: dict[str, Any], default: type[Validator] = Draft202012Validator
) -> Validator:
    """An empty registry means a `$ref` to a URL is never fetched."""
    version = validator_for(schema, default=default)
    return version(schema, registry=referencing.Registry(), format_checker=FormatChecker())


def validation_errors(
    validator: Validator, instance: Any, show: Callable[[Any], Any]
) -> tuple[int, list[tuple[str, str, str]]]:
    """(error count, the first errors as (location, message, rule)).

    Raises ToolError if the schema itself cannot be applied.
    """
    try:
        errors = sorted(validator.iter_errors(instance), key=lambda e: str(e.path))
    except (
        schema_exceptions.UnknownType,
        schema_exceptions._WrappedReferencingError,
        RecursionError,
        TypeError,
        ValueError,
        re.error,
    ) as error:
        raise ToolError(f"The schema cannot be applied: {str(error)[:300]}") from error
    shown = [_closest(e) for e in errors[:MAX_ERRORS]]
    return len(errors), [
        (body_location(e.absolute_path), str(show(e.message)), str(e.validator))
        for e in shown
    ]


def check_user_schema(schema: dict[str, Any]) -> Validator:
    validator = build_validator(schema)
    try:
        type(validator).check_schema(schema)
    except schema_exceptions.SchemaError as error:
        raise ToolError(f"Invalid JSON Schema: {error.message[:300]}") from None
    return validator
