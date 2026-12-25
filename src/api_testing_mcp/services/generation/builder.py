"""Build a valid baseline request for an endpoint, and test cases from it."""

from __future__ import annotations

import copy
import re
from dataclasses import dataclass, field
from typing import Any
from urllib.parse import quote

from ...schemas import (
    AssertionSpec,
    RequestTemplate,
    StepSpec,
    TestCaseSpec,
)
from .context import EndpointContext
from .sampling import declared_value, flatten, sample, schema_type

PATH_PARAMETER = re.compile(r"\{([^{}]+)\}")
CREDENTIAL_FIELDS = {"email", "username", "password"}
LOGIN_PATH = re.compile(r"(log|sign)[-_]?in|tokens?|sessions?|authenticate", re.IGNORECASE)


def variable_name(name: str) -> str:
    return re.sub(r"[^A-Za-z0-9_.-]", "_", name).lstrip(".-0123456789") or "value"


def placeholder(name: str) -> str:
    return f"{{{{{variable_name(name)}}}}}"


@dataclass
class Baseline:
    """The pieces of a valid request, kept apart so one can be changed."""

    context: EndpointContext
    path: dict[str, Any] = field(default_factory=dict)
    query: dict[str, Any] = field(default_factory=dict)
    headers: dict[str, str] = field(default_factory=dict)
    body: Any = None
    body_schema: dict[str, Any] | None = None

    @property
    def is_form(self) -> bool:
        return "x-www-form-urlencoded" in self.headers.get("Content-Type", "")

    @property
    def is_login(self) -> bool:
        """Whether success needs the credentials of a real account."""
        operation = self.context.operation
        return (
            operation.method == "POST"
            and bool(LOGIN_PATH.fullmatch(operation.path.rstrip("/").split("/")[-1]))
            and isinstance(self.body, dict)
            and "password" in {name.lower() for name in self.body}
        )

    def clone(self) -> Baseline:
        return Baseline(
            self.context,
            dict(self.path),
            dict(self.query),
            dict(self.headers),
            copy.deepcopy(self.body),
            self.body_schema,
        )

    def request(self, *, use_auth: bool = True) -> RequestTemplate:
        def fill(match: re.Match[str]) -> str:
            value = str(self.path.get(match[1], placeholder(match[1])))
            return value if value.startswith("{{") else quote(value, safe="")

        operation = self.context.operation
        return RequestTemplate(
            method=operation.method,
            url=self.context.path_prefix + PATH_PARAMETER.sub(fill, operation.path),
            headers=self.headers,
            params=self.query,
            body=self.body,
            use_auth=use_auth,
        )


def build_baseline(context: EndpointContext) -> Baseline:
    baseline = Baseline(context)
    for parameter in context.parameters:
        name, location = parameter["name"], parameter["in"]
        schema = flatten(parameter["schema"])
        found, declared = declared_value(schema)
        if location == "path":
            # Real IDs rarely match invented ones, so ask for them.
            baseline.path[name] = declared if found else placeholder(name)
        elif not parameter["required"]:
            continue
        elif location == "query":
            baseline.query[name] = sample(schema)
        elif location == "header" and name.lower() != "authorization":
            baseline.headers[name] = str(sample(schema))

    content = context.body_content
    if content:
        media = "application/json" if "application/json" in content else next(iter(content))
        if "json" in media or "x-www-form-urlencoded" in media:
            baseline.body_schema = flatten(content[media])
            baseline.body = sample(baseline.body_schema)
            if "x-www-form-urlencoded" in media:
                baseline.headers["Content-Type"] = media
    if baseline.is_login:
        for name in baseline.body:
            if name.lower() in CREDENTIAL_FIELDS:
                baseline.body[name] = placeholder(name.lower())
    return baseline


def success_status(context: EndpointContext) -> AssertionSpec:
    codes = [int(s) for s in context.operation.response_schema if re.fullmatch(r"2\d\d", s)]
    return status_assertion(sorted(codes) or [200, 201, 204])


def status_assertion(codes: list[int]) -> AssertionSpec:
    if len(codes) == 1:
        return AssertionSpec(field="status", operator="equals", expected=codes[0])
    return AssertionSpec(field="status", operator="in", expected=codes)


def rejected_status(context: EndpointContext, *extra: int) -> AssertionSpec:
    """Statuses that count as correctly refusing bad input."""
    documented = {
        int(s) for s in context.operation.response_schema if re.fullmatch(r"4\d\d", s)
    }
    codes = {400, 422, *extra} | (documented - {401, 403, 404, 409, 429})
    return status_assertion(sorted(codes))


def body_assertions(context: EndpointContext) -> list[AssertionSpec]:
    """Check the response type and required properties."""
    schema = flatten(context.success_schema)
    kind = schema_type(schema)
    if kind not in ("object", "array"):
        return []
    assertions = [AssertionSpec(field="body", operator="type", expected=kind)]
    for name in schema.get("required", [])[:10]:
        assertions.append(AssertionSpec(field=f'body["{name}"]', operator="exists"))
        property_type = schema_type(flatten(schema.get("properties", {}).get(name)))
        nullable = flatten(schema.get("properties", {}).get(name)).get("nullable")
        if property_type and not nullable:
            assertions.append(
                AssertionSpec(
                    field=f'body["{name}"]', operator="type", expected=property_type
                )
            )
    return assertions


def make_case(
    context: EndpointContext,
    title: str,
    test_type: str,
    priority: str,
    request: RequestTemplate,
    assertions: list[AssertionSpec],
    description: str | None = None,
) -> TestCaseSpec:
    return TestCaseSpec(
        api_id=context.api_id,
        name=f"{context.label}: {title}",
        description=description,
        test_type=test_type,
        priority=priority,
        steps=[
            StepSpec(
                name=context.label,
                endpoint_id=context.endpoint_id,
                request=request,
                assertions=assertions,
            )
        ],
    )


def happy_path_cases(context: EndpointContext) -> list[TestCaseSpec]:
    return [
        make_case(
            context,
            "valid request succeeds",
            "happy_path",
            "high",
            build_baseline(context).request(),
            [success_status(context), *body_assertions(context)],
        )
    ]
