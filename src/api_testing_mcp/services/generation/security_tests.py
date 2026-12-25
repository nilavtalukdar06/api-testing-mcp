"""Authentication and authorization cases."""

from __future__ import annotations

import base64
import json

from ...schemas import AssertionSpec, TestCaseSpec
from .builder import (
    PATH_PARAMETER,
    Baseline,
    build_baseline,
    make_case,
    placeholder,
    status_assertion,
    variable_name,
)
from .context import EndpointContext


def _jwt(header: dict, payload: dict, signature: str) -> str:
    def encode(part: dict) -> str:
        return base64.urlsafe_b64encode(json.dumps(part).encode()).rstrip(b"=").decode()

    return f"{encode(header)}.{encode(payload)}.{signature}"


EXPIRED_JWT = _jwt({"alg": "HS256", "typ": "JWT"}, {"sub": "1", "exp": 1}, "aW52YWxpZA")
UNSIGNED_JWT = _jwt({"alg": "none", "typ": "JWT"}, {"sub": "1", "role": "admin"}, "")


def _credential_cases(context: EndpointContext) -> list[TestCaseSpec]:
    """Requests with missing or bad credentials must all be refused."""
    denied = status_assertion([401, 403])
    baseline = build_baseline(context)
    # (title, headers, query)
    attempts: list[tuple[str, dict, dict]] = [("without credentials", {}, {})]

    api_keys = [s for s in context.schemes if s.get("type") == "apiKey"]
    for scheme in api_keys:
        name, location = str(scheme.get("name")), scheme.get("in")
        headers, query = {}, {}
        if location == "query":
            query[name] = "invalid-api-key"
        elif location == "cookie":
            headers["Cookie"] = f"{name}=invalid-api-key"
        else:
            headers[name] = "invalid-api-key"
        attempts.append((f"with an invalid {name}", headers, query))

    basic = any(
        s.get("type") == "basic" or str(s.get("scheme", "")).lower() == "basic"
        for s in context.schemes
    )
    if basic:
        wrong = base64.b64encode(b"invalid:invalid").decode()
        attempts.append(("with wrong basic credentials", {"Authorization": f"Basic {wrong}"}, {}))

    # Bearer is also the fallback when the spec does not say which scheme.
    if not (api_keys or basic) or any(
        s.get("type") in ("oauth2", "openIdConnect")
        or str(s.get("scheme", "")).lower() == "bearer"
        for s in context.schemes
    ):
        for title, value in (
            ("with an invalid token", "Bearer invalid-token"),
            ("with an expired token", f"Bearer {EXPIRED_JWT}"),
            ("with an unsigned (alg=none) token", f"Bearer {UNSIGNED_JWT}"),
            ("with a malformed Authorization header", "NotAScheme"),
        ):
            attempts.append((title, {"Authorization": value}, {}))

    cases = []
    for title, headers, query in attempts:
        changed = baseline.clone()
        changed.headers.update(headers)
        changed.query.update(query)
        cases.append(
            make_case(context, f"rejected {title}", "security", "critical",
                      changed.request(use_auth=False), [denied])
        )
    return cases


def _authorization_cases(context: EndpointContext) -> list[TestCaseSpec]:
    """A valid user must not reach what belongs to someone else."""
    cases = []
    names = PATH_PARAMETER.findall(context.operation.path)
    if names:
        baseline = build_baseline(context)
        # The last path parameter names the resource being addressed.
        target = names[-1]
        baseline.path[target] = placeholder(f"other_user_{variable_name(target)}")
        cases.append(
            make_case(
                context,
                f"cannot access another user's {target}",
                "security",
                "critical",
                baseline.request(),
                [status_assertion([403, 404])],
                "Set the variable to a resource owned by a different account.",
            )
        )

    escalation: Baseline = build_baseline(context)
    if context.operation.method in ("POST", "PUT", "PATCH") and isinstance(escalation.body, dict):
        declared = (escalation.body_schema or {}).get("properties", {})
        extra = {k: v for k, v in (("role", "admin"), ("is_admin", True)) if k not in declared}
        if extra:
            escalation.body.update(extra)
            cases.append(
                make_case(
                    context,
                    "ignores privilege fields in the body",
                    "security",
                    "high",
                    escalation.request(),
                    [
                        status_assertion([200, 201, 202, 204, 400, 403, 422]),
                        *(
                            AssertionSpec(field=f"body.{k}", operator="not_equals", expected=v)
                            for k, v in extra.items()
                        ),
                    ],
                )
            )
    return cases


def security_cases(context: EndpointContext) -> list[TestCaseSpec]:
    if not context.secured:
        return []
    return _credential_cases(context) + _authorization_cases(context)
