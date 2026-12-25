"""Run one test step and record its result."""

from __future__ import annotations

import json
import uuid
from typing import Any

from fastmcp.exceptions import ToolError

from ...db import get_session
from ...models import AssertionResult, Environment, StepResult
from ...schemas import RequestSpec
from ..execution.extraction import SENSITIVE_NAME, extract_value
from ..execution.prepare import PreparedRequest, prepare_request
from ..execution.redaction import MASK, mask_headers, redact
from ..execution.send import TIMEOUT_SECONDS, Outcome, send_request
from .assertions import Verdict, evaluate, parse_body
from .plan import PlannedStep

MAX_STORED_BODY = 20_000
MAX_STORED_VALUE = 1_000
SENSITIVE_FIELDS = {
    "access_token", "accesstoken", "refresh_token", "refreshtoken", "id_token",
    "token", "jwt", "password", "secret", "client_secret", "api_key", "apikey",
}


def _sensitive_values(node: Any) -> set[str]:
    """Tokens and passwords a response carries, so they are not stored."""
    found: set[str] = set()
    if isinstance(node, dict):
        for key, value in node.items():
            if key.lower() in SENSITIVE_FIELDS and isinstance(value, str):
                found.add(value)
            else:
                found |= _sensitive_values(value)
    elif isinstance(node, list):
        for item in node:
            found |= _sensitive_values(item)
    return found


def _shorten(value: Any, limit: int) -> Any:
    text = value if isinstance(value, str) else json.dumps(value)
    return value if len(text) <= limit else f"{text[:limit]}... (truncated)"


def run_step(
    execution_id: uuid.UUID,
    case_id: uuid.UUID,
    step: PlannedStep,
    api_id: uuid.UUID,
    environment_id: uuid.UUID,
    variables: dict[str, str],
) -> bool:
    """Send the step's request, check it and add extracted values to
    `variables`. Returns whether it passed."""
    try:
        with get_session() as session:
            prepared = prepare_request(
                session,
                RequestSpec(api_id=api_id, **step.request),
                environment=session.get(Environment, environment_id),
                overrides=variables,
            )
    except (ToolError, ValueError) as error:
        _record(execution_id, case_id, step, "failed", error=str(error))
        return False
    prepared.secrets |= {v for k, v in variables.items() if SENSITIVE_NAME.search(k)}

    timeout = step.timeout_ms / 1000 if step.timeout_ms else TIMEOUT_SECONDS
    outcome = send_request(prepared, timeout)

    verdicts: list[tuple[uuid.UUID, Any, Verdict]] = []
    problems: list[str] = []
    if outcome.error:
        problems.append(outcome.error)
    else:
        for assertion in step.assertions:
            verdict = evaluate(
                assertion.field, assertion.operator, assertion.expected, outcome
            )
            verdicts.append((assertion.id, assertion.expected, verdict))
        if not step.assertions and outcome.status_code >= 400:
            problems.append(
                f"HTTP {outcome.status_code} (a step without assertions expects "
                "a status below 400)"
            )
    passed = not problems and all(v.passed for _, _, v in verdicts)

    if passed:
        response = {
            "headers": outcome.headers,
            "cookies": outcome.cookies,
            "body": outcome.body,
            "truncated": outcome.truncated,
        }
        for name, expression in step.extract.items():
            try:
                value = extract_value(expression, outcome.status_code, response)
            except ToolError as error:
                problems.append(f"could not extract {name} ({expression}): {error}")
                passed = False
                continue
            variables[name] = value
            if SENSITIVE_NAME.search(f"{name} {expression}"):
                prepared.secrets.add(value)

    _record(
        execution_id, case_id, step, "passed" if passed else "failed",
        prepared=prepared, outcome=outcome, verdicts=verdicts,
        error="; ".join(problems) or None,
    )
    return passed


def record_skipped(execution_id: uuid.UUID, case_id: uuid.UUID, step: PlannedStep) -> None:
    _record(execution_id, case_id, step, "skipped", error="an earlier step failed")


def _record(
    execution_id: uuid.UUID,
    case_id: uuid.UUID,
    step: PlannedStep,
    status: str,
    *,
    prepared: PreparedRequest | None = None,
    outcome: Outcome | None = None,
    verdicts: list[tuple[uuid.UUID, Any, Verdict]] | None = None,
    error: str | None = None,
) -> None:
    result = StepResult(
        execution_id=execution_id,
        test_case_id=case_id,
        test_step_id=step.id,
        status=status,
    )
    secrets: set[str] = set()
    if prepared and outcome:
        body = parse_body(outcome.body)
        secrets = (
            prepared.secrets | _sensitive_values(body) | set(outcome.cookies.values())
        )
        result.request_data = redact(
            {
                "method": prepared.method,
                "url": prepared.url,
                "headers": mask_headers(prepared.headers, prepared.sensitive_headers),
                "body": prepared.body,
            },
            secrets,
        )
        result.response_data = {
            "headers": redact(mask_headers(outcome.headers, ["set-cookie"]), secrets),
            "cookies": dict.fromkeys(outcome.cookies, MASK),
            "body": _shorten(redact(body, secrets), MAX_STORED_BODY),
        }
        result.actual_status_code = outcome.status_code
        result.duration_ms = outcome.duration_ms
    result.error_message = redact(error, secrets)
    result.assertion_results = [
        AssertionResult(
            assertion_id=assertion_id,
            status="passed" if verdict.passed else "failed",
            actual_value=_shorten(redact(verdict.actual, secrets), MAX_STORED_VALUE),
            expected_value=expected,
            error_message=redact(verdict.message, secrets),
        )
        for assertion_id, expected, verdict in verdicts or []
    ]
    with get_session() as session:
        session.add(result)
