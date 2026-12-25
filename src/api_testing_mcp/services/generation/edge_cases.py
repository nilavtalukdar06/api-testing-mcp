"""Boundary and invalid-input cases, each changing one thing in a valid request."""

from __future__ import annotations

from collections.abc import Callable, Iterator
from typing import Any

from ...schemas import TestCaseSpec
from .builder import (
    CREDENTIAL_FIELDS,
    Baseline,
    build_baseline,
    make_case,
    rejected_status,
    success_status,
)
from .context import EndpointContext
from .sampling import (
    MAX_GENERATED_LENGTH,
    bounds,
    flatten,
    sample,
    schema_type,
    string_of_length,
)

# (title, value, whether the API should accept it)
Variant = tuple[str, Any, bool]
INVALID_FORMATS = {
    "email": "not-an-email",
    "uuid": "not-a-uuid",
    "date": "2025-13-45",
    "date-time": "not-a-date-time",
    "uri": "not a uri",
    "ipv4": "999.999.999.999",
}


def variants(schema: dict[str, Any], *, in_body: bool) -> Iterator[Variant]:
    kind = schema_type(schema)
    if "enum" in schema:
        yield "value outside the enum", "__not_an_option__", False
        return

    if kind in ("integer", "number"):
        yield "wrong type", "not-a-number", False
        step = 1 if kind == "integer" else 0.001
        low, high = bounds(schema)
        if low is not None:
            yield "below minimum", low - step, False
            yield "at minimum", low, True
        if high is not None:
            yield "above maximum", high + step, False
            yield "at maximum", high, True
    elif kind == "boolean":
        yield "wrong type", "not-a-boolean", False
    elif kind == "string":
        if in_body:  # In a URL, header or form, every value is a string.
            yield "wrong type", 12345, False
        if schema.get("format") in INVALID_FORMATS:
            yield f"invalid {schema['format']}", INVALID_FORMATS[schema["format"]], False
            return
        # A pattern would make invented boundary strings invalid for another reason.
        if "pattern" in schema:
            return
        low, high = schema.get("minLength", 0), schema.get("maxLength")
        if low > 0:
            yield "shorter than minLength", string_of_length(low - 1), False
            if low <= MAX_GENERATED_LENGTH:
                yield "exactly minLength", string_of_length(low), True
        if high is not None and high < MAX_GENERATED_LENGTH:
            yield "longer than maxLength", string_of_length(high + 1), False
            yield "exactly maxLength", string_of_length(high), True
    elif kind == "array" and in_body:
        yield "wrong type", "not-an-array", False
        item = sample(schema.get("items", {}))
        low, high = schema.get("minItems", 0), schema.get("maxItems")
        if low > 0:
            yield "fewer than minItems", [item] * (low - 1), False
        if high is not None and high < 100:
            yield "more than maxItems", [item] * (high + 1), False
    elif kind == "object" and in_body:
        yield "wrong type", "not-an-object", False


def edge_cases(context: EndpointContext) -> list[TestCaseSpec]:
    """Ordered with the most valuable first, so a cap drops the least."""
    baseline = build_baseline(context)
    missing: list[TestCaseSpec] = []
    invalid: list[TestCaseSpec] = []
    boundaries: list[TestCaseSpec] = []

    def add(
        target: list[TestCaseSpec],
        title: str,
        change: Callable[[Baseline], None],
        *,
        accepted: bool = False,
        extra_status: tuple[int, ...] = (),
    ) -> None:
        changed = baseline.clone()
        change(changed)
        expected = (
            success_status(context)
            if accepted
            else rejected_status(context, *extra_status)
        )
        priority = "low" if accepted else "medium"
        target.append(
            make_case(context, title, "edge_case", priority, changed.request(), [expected])
        )

    for parameter in context.parameters:
        name, location = parameter["name"], parameter["in"]
        if location not in ("path", "query", "header") or name.lower() == "authorization":
            continue
        schema = flatten(parameter["schema"])
        attribute = "headers" if location == "header" else location

        def assign(b: Baseline, value: Any, attribute=attribute, name=name) -> None:
            if attribute == "headers":
                value = str(value)
            getattr(b, attribute)[name] = value

        if parameter["required"] and location != "path":
            add(missing, f"missing {location} parameter {name}",
                lambda b, attribute=attribute, name=name: getattr(b, attribute).pop(name, None))
        for title, value, accepted in variants(schema, in_body=False):
            if location == "path" and value == "":
                continue  # An empty segment would address a different route.
            add(
                boundaries if accepted else invalid,
                f"{location} {name}: {title}",
                lambda b, value=value, assign=assign: assign(b, value),
                accepted=accepted,
                extra_status=(404,) if location == "path" else (),
            )
        if location == "path":
            absent = (
                "00000000-0000-0000-0000-000000000000"
                if schema.get("format") == "uuid"
                else 999999999
            )
            add(missing, f"path {name}: resource does not exist",
                lambda b, value=absent, assign=assign: assign(b, value),
                extra_status=(404,))

    schema = baseline.body_schema
    if schema and isinstance(baseline.body, dict):
        # A login may answer bad input the way it answers a wrong password.
        refused = (401,) if baseline.is_login else ()
        properties = {
            name: flatten(value)
            for name, value in schema.get("properties", {}).items()
            if not flatten(value).get("readOnly")
        }
        required = [n for n in schema.get("required", []) if n in properties]
        for name in required:
            add(missing, f"missing body field {name}",
                lambda b, name=name: b.body.pop(name, None), extra_status=refused)
            declared = properties[name]
            kinds = declared.get("type")
            nullable = declared.get("nullable") or (isinstance(kinds, list) and "null" in kinds)
            if not nullable and not baseline.is_form:  # Forms have no null.
                add(invalid, f"body {name}: null",
                    lambda b, name=name: b.body.__setitem__(name, None),
                    extra_status=refused)
        for name, declared in properties.items():
            for title, value, accepted in variants(declared, in_body=not baseline.is_form):
                if accepted and baseline.is_login and name.lower() in CREDENTIAL_FIELDS:
                    continue  # Valid in form, but not a real account.
                add(
                    boundaries if accepted else invalid,
                    f"body {name}: {title}",
                    lambda b, name=name, value=value: b.body.__setitem__(name, value),
                    accepted=accepted,
                    extra_status=refused,
                )
        if required:
            add(missing, "empty body object", lambda b: setattr(b, "body", {}),
                extra_status=refused)
        if schema.get("additionalProperties") is False:
            add(invalid, "unexpected body field",
                lambda b: b.body.__setitem__("unexpected_field", "x"))

    if baseline.body_schema and "Content-Type" not in baseline.headers:
        def malformed(b: Baseline) -> None:
            b.body = '{"unterminated": '
            b.headers["Content-Type"] = "application/json"

        add(invalid, "malformed JSON body", malformed)

    return missing + invalid + boundaries
