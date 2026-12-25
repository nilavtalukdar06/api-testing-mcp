"""`{{variable}}` substitution.

Variables are strings. A value that is exactly `{{variable|json}}` is replaced
by the parsed value instead, so that numbers and booleans keep their type.
"""

from __future__ import annotations

import json
import re
from typing import Any

from fastmcp.exceptions import ToolError

PLACEHOLDER = re.compile(r"\{\{\s*([A-Za-z_][A-Za-z0-9_.-]*)\s*(\|\s*json\s*)?\}\}")


def substitute(value: Any, variables: dict[str, str]) -> Any:
    """Replace placeholders in every string inside `value`."""
    if isinstance(value, str):

        def lookup(match: re.Match[str]) -> str:
            name = match[1]
            if name not in variables:
                raise ToolError(f"Unknown variable {{{{{name}}}}}")
            return variables[name]

        if (whole := PLACEHOLDER.fullmatch(value)) and whole[2]:
            text = lookup(whole)
            try:
                return json.loads(text)
            except ValueError:
                return text
        return PLACEHOLDER.sub(lookup, value)
    if isinstance(value, dict):
        return {
            substitute(k, variables): substitute(v, variables) for k, v in value.items()
        }
    if isinstance(value, list):
        return [substitute(item, variables) for item in value]
    return value
