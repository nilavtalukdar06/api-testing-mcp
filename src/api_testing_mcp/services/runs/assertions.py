"""Evaluate assertions against a response."""

from __future__ import annotations

import json
import re
from dataclasses import dataclass
from typing import Any

from fastmcp.exceptions import ToolError

from ..execution.extraction import walk_path
from ..execution.send import Outcome

_MISSING = object()
FIELD_ROOT = re.compile(r"(status|headers|body|duration_ms)(?=$|\.|\[)")


@dataclass(frozen=True)
class Verdict:
    passed: bool
    actual: Any
    message: str | None = None


def parse_body(text: str) -> Any:
    try:
        return json.loads(text)
    except ValueError:
        return text


def _resolve(field: str, outcome: Outcome) -> Any:
    """The value a field names, or _MISSING."""
    root = FIELD_ROOT.match(field)
    if not root:
        raise ToolError("field must start with status, headers, body or duration_ms")
    source, path = root[1], field[root.end() :]
    if source == "status":
        node: Any = outcome.status_code
    elif source == "duration_ms":
        node = outcome.duration_ms
    elif source == "headers":  # Header names are case-insensitive.
        node, path = outcome.headers, path.lower()
    else:
        node = parse_body(outcome.body)
    try:
        return walk_path(node, path)
    except ToolError:
        return _MISSING


def _equal(a: Any, b: Any) -> bool:
    """Like ==, but true is not 1."""
    return isinstance(a, bool) == isinstance(b, bool) and a == b


def _has_type(value: Any, name: str) -> bool:
    if name == "null":
        return value is None
    if name in ("integer", "number"):
        allowed = int if name == "integer" else (int, float)
        return isinstance(value, allowed) and not isinstance(value, bool)
    kinds = {"object": dict, "array": list, "string": str, "boolean": bool}
    return name in kinds and isinstance(value, kinds[name])


def _compare(operator: str, value: Any, expected: Any) -> bool:
    missing = value is _MISSING
    if operator == "exists":
        return missing == (expected is False)
    # "Not" checks hold for a field that is absent altogether.
    if operator == "not_equals":
        return missing or not _equal(value, expected)
    if operator == "not_in":
        return missing or not any(_equal(value, item) for item in expected)
    if missing:
        return False
    if operator == "equals":
        return _equal(value, expected)
    if operator == "in":
        return any(_equal(value, item) for item in expected)
    if operator == "type":
        return _has_type(value, expected)
    if operator == "contains":
        return expected in value
    if operator == "less_than":
        return value < expected
    raise ToolError(f"unknown operator {operator!r}")


def evaluate(field: str, operator: str, expected: Any, outcome: Outcome) -> Verdict:
    try:
        if field.startswith("body") and outcome.truncated:
            return Verdict(False, None, "the response body was truncated")
        value = _resolve(field, outcome)
        passed = _compare(operator, value, expected)
    except (ToolError, TypeError) as error:
        return Verdict(False, None, f"could not evaluate: {error}")
    if value is _MISSING:
        return Verdict(passed, None, None if passed else "field is missing")
    return Verdict(passed, value)
