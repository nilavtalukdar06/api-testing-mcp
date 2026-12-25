"""Produce values that satisfy a JSON schema."""

from __future__ import annotations

from typing import Any

MAX_DEPTH = 6
MAX_GENERATED_LENGTH = 10_000
FORMAT_SAMPLES = {
    "email": "user@example.com",
    "uuid": "3fa85f64-5717-4562-b3fc-2c963f66afa6",
    "date": "2025-01-15",
    "date-time": "2025-01-15T10:30:00Z",
    "uri": "https://example.com/resource",
    "url": "https://example.com/resource",
    "ipv4": "192.0.2.1",
    "password": "Passw0rd!2025",
}


def flatten(schema: Any) -> dict[str, Any]:
    """Merge `allOf` and pick the first non-null `oneOf`/`anyOf` branch."""
    if not isinstance(schema, dict):
        return {}
    result = {k: v for k, v in schema.items() if k not in ("allOf", "oneOf", "anyOf")}
    for key in ("oneOf", "anyOf"):
        branches = [flatten(b) for b in schema.get(key) or []]
        branch = next((b for b in branches if b.get("type") != "null"), None)
        if branch:
            result = _merge(result, branch)
    for part in schema.get("allOf") or []:
        result = _merge(result, flatten(part))
    return result


def _merge(a: dict[str, Any], b: dict[str, Any]) -> dict[str, Any]:
    merged = {**a, **b}
    if "properties" in a or "properties" in b:
        merged["properties"] = {**a.get("properties", {}), **b.get("properties", {})}
    if "required" in a or "required" in b:
        merged["required"] = list(
            dict.fromkeys([*a.get("required", []), *b.get("required", [])])
        )
    return merged


def schema_type(schema: dict[str, Any]) -> str | None:
    kind = schema.get("type")
    if isinstance(kind, list):
        return next((k for k in kind if k != "null"), None)
    if kind:
        return kind
    if "properties" in schema:
        return "object"
    if "items" in schema:
        return "array"
    return None


def declared_value(schema: dict[str, Any]) -> tuple[bool, Any]:
    """A value the spec itself offers, if any."""
    for key in ("const", "example", "default"):
        if key in schema:
            return True, schema[key]
    for key in ("examples", "enum"):
        values = schema.get(key)
        if isinstance(values, list) and values:
            return True, values[0]
    return False, None


def string_of_length(length: int) -> str:
    return "a" * length


def sample(schema: Any, depth: int = 0) -> Any:
    schema = flatten(schema)
    found, value = declared_value(schema)
    if found:
        return value

    kind = schema_type(schema)
    if kind == "object":
        properties = schema.get("properties", {})
        required = schema.get("required", [])
        # The smallest valid object; everything writable if nothing is required.
        names = required or list(properties)
        return {
            name: sample(properties.get(name, {}), depth + 1)
            for name in names
            if depth < MAX_DEPTH and not flatten(properties.get(name)).get("readOnly")
        }
    if kind == "array":
        if depth >= MAX_DEPTH:
            return []
        count = min(max(schema.get("minItems", 1), 1), 20)
        return [sample(schema.get("items", {}), depth + 1) for _ in range(count)]
    if kind == "integer" or kind == "number":
        return _number(schema, kind)
    if kind == "boolean":
        return True
    return _string(schema)


def _number(schema: dict[str, Any], kind: str) -> int | float:
    step = 1 if kind == "integer" else 0.5
    low, high = bounds(schema)
    value = 1 if kind == "integer" else 1.5
    if low is not None and value < low:
        value = low
    if high is not None and value > high:
        value = high if low is None else max(low, high - step)
    return int(value) if kind == "integer" else value


def bounds(schema: dict[str, Any]) -> tuple[float | None, float | None]:
    """Inclusive minimum and maximum, covering both exclusive-bound styles."""
    step = 1 if schema_type(schema) == "integer" else 0.001
    low, high = schema.get("minimum"), schema.get("maximum")
    exclusive_low = schema.get("exclusiveMinimum")
    exclusive_high = schema.get("exclusiveMaximum")
    if exclusive_low is True and low is not None:
        low += step
    elif type(exclusive_low) in (int, float):
        low = exclusive_low + step
    if exclusive_high is True and high is not None:
        high -= step
    elif type(exclusive_high) in (int, float):
        high = exclusive_high - step
    return low, high


def _string(schema: dict[str, Any]) -> str:
    value = FORMAT_SAMPLES.get(schema.get("format", ""), "string")
    minimum = min(schema.get("minLength", 0), MAX_GENERATED_LENGTH)
    maximum = schema.get("maxLength")
    if len(value) < minimum:
        value += "a" * (minimum - len(value))
    if maximum is not None:
        value = value[:maximum]
    return value
